//! The commands of view graphics ([`archbuilder_model::graphics`]):
//! `archbuilder.view.set_override` and `archbuilder.view.set_filter` (on a view or a view
//! template), `archbuilder.view.set_display` (on a 3D view or a view template),
//! `archbuilder.view.displace` (on a 3D view),
//! `archbuilder.view_filter.create`, `set` and `delete`,
//! `archbuilder.view_template.create`, `set`, `apply` and `delete`, and
//! `archbuilder.object_style.set`. Each is one transaction, so one undo step.

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::filter_rule::{Condition, Conditions, Group, Test};
use archbuilder_model::graphics::{self, Override, Template, filter_field, style_field};
use archbuilder_model::model_view::VisualStyle;
use archbuilder_model::types::{
    MODEL_VIEW, OBJECT_STYLE, PLAN_VIEW, PROJECT, STOREY, VIEW_FILTER, VIEW_TEMPLATE,
};
use archbuilder_model::view::{Category, Detail};
use archbuilder_model::view_look::{Fade, Look};
use archbuilder_model::{explode, names, spatial, sun, types, view, view_look, view_settings};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::structure::{create, ensure_valid, expect};

/// The identifier of the category override command.
pub const SET_OVERRIDE: &str = "archbuilder.view.set_override";
/// The identifier of the element override command.
pub const OVERRIDE_ELEMENTS: &str = "archbuilder.view.override_elements";
/// The identifier of the view filter command.
pub const SET_FILTER: &str = "archbuilder.view.set_filter";
/// The identifier of the command that sets how a 3D view is displayed.
pub const SET_DISPLAY: &str = "archbuilder.view.set_display";
/// The identifier of the command that presents a section or an elevation.
pub const SET_PRESENTATION: &str = "archbuilder.view.set_presentation";
/// The identifier of the command that draws elements away from their place in a 3D view.
pub const DISPLACE: &str = "archbuilder.view.displace";
/// The identifier of the create-filter command.
pub const FILTER_CREATE: &str = "archbuilder.view_filter.create";
/// The identifier of the change-filter command.
pub const FILTER_SET: &str = "archbuilder.view_filter.set";
/// The identifier of the delete-filter command.
pub const FILTER_DELETE: &str = "archbuilder.view_filter.delete";
/// The identifier of the create-template command.
pub const TEMPLATE_CREATE: &str = "archbuilder.view_template.create";
/// The identifier of the change-template command.
pub const TEMPLATE_SET: &str = "archbuilder.view_template.set";
/// The identifier of the apply-template command.
pub const TEMPLATE_APPLY: &str = "archbuilder.view_template.apply";
/// The identifier of the delete-template command.
pub const TEMPLATE_DELETE: &str = "archbuilder.view_template.delete";
/// The identifier of the object style command.
pub const STYLE_SET: &str = "archbuilder.object_style.set";

/// A message of the catalog, named by identifier.
struct Msg {
    message_id: &'static str,
}

/// The kinds of element graphics are set for.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CategoryParam {
    /// Walls.
    Wall,
    /// Floors.
    Floor,
    /// Roofs.
    Roof,
    /// Ceilings.
    Ceiling,
    /// Doors.
    Door,
    /// Windows.
    Window,
    /// Stairs.
    Stair,
    /// Rooms.
    Room,
    /// Shafts and openings.
    Opening,
    /// Railings.
    Railing,
    /// Ramps.
    Ramp,
    /// Components.
    Component,
    /// Ducts.
    Duct,
    /// Pipes.
    Pipe,
    /// Cable trays and conduits.
    Electrical,
    /// Columns.
    Column,
    /// Beams, braces and trusses.
    Framing,
    /// Foundations.
    Foundation,
    /// Reinforcement.
    Rebar,
}

impl CategoryParam {
    fn category(self) -> Category {
        match self {
            Self::Wall => Category::Wall,
            Self::Floor => Category::Floor,
            Self::Roof => Category::Roof,
            Self::Ceiling => Category::Ceiling,
            Self::Door => Category::Door,
            Self::Window => Category::Window,
            Self::Stair => Category::Stair,
            Self::Room => Category::Room,
            Self::Opening => Category::Opening,
            Self::Railing => Category::Railing,
            Self::Ramp => Category::Ramp,
            Self::Component => Category::Component,
            Self::Duct => Category::Duct,
            Self::Pipe => Category::Pipe,
            Self::Electrical => Category::Electrical,
            Self::Column => Category::Column,
            Self::Framing => Category::Framing,
            Self::Foundation => Category::Foundation,
            Self::Rebar => Category::Rebar,
        }
    }
}

fn checked(p: Override) -> Result<Override> {
    let bad = |what: &str| Error::new(codes::VALUE_INVALID).with_arg("field", what.to_owned());
    if p.color
        .as_deref()
        .is_some_and(|c| graphics::parse_color(c).is_none())
    {
        return Err(bad("color"));
    }
    let (min, max) = graphics::WEIGHT_RANGE;
    if p.weight.is_some_and(|w| !(min..=max).contains(&w)) {
        return Err(bad("weight"));
    }
    Ok(p)
}

fn project_of(snapshot: &Snapshot) -> Option<ObjectId> {
    spatial::objects(snapshot, PROJECT).first().map(|p| p.id)
}

/// The record of kind `key` named by `text`: its identifier or its name.
fn named(snapshot: &Snapshot, key: &str, text: &str) -> Result<ObjectId> {
    spatial::objects(snapshot, key)
        .into_iter()
        .find(|o| {
            o.id.to_string() == text
                || archbuilder_model::types::text(&o.values, 0)
                    .is_some_and(|n| names::same(n, text))
        })
        .map(|o| o.id)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH).with_arg("expected", key))
}

/// The view or view template graphics are written to, and whether it is a template. A storey
/// takes its default view.
fn target(ctx: &mut Context<'_>, id: ObjectId) -> Result<(ObjectId, bool)> {
    match spatial::type_of(ctx.snapshot(), id).as_deref() {
        Some(VIEW_TEMPLATE) => Ok((id, true)),
        Some(PLAN_VIEW | MODEL_VIEW | STOREY) => Ok((crate::view::real_view(ctx, id)?, false)),
        _ => Err(Error::new(codes::KIND_MISMATCH)),
    }
}

/// The record's graphics list `field` and, for a view, the refusal when its template sets it.
fn list_of(ctx: &Context<'_>, id: ObjectId, field: &str) -> Result<(Vec<Option<Value>>, usize)> {
    let object =
        spatial::get(ctx.snapshot(), id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let key = spatial::type_of(ctx.snapshot(), id).unwrap_or_default();
    if graphics::controls(ctx.snapshot(), &object, field) {
        return Err(Error::new(codes::VIEW_CONTROLLED).with_arg("field", field.to_owned()));
    }
    let at = ctx
        .snapshot()
        .registry()
        .get(&key)
        .and_then(|d| d.schema.fields.iter().position(|f| f.name == field))
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    Ok((object.values.clone(), at))
}

fn write(ctx: &mut Context<'_>, id: ObjectId, field: &str, value: Option<Value>) -> Result<()> {
    let at = list_of(ctx, id, field)?;
    if at.0.get(at.1).cloned().flatten() != value {
        ctx.txn()?.modify(id, FieldPath::new(field), value)?;
    }
    ensure_valid(ctx)
}

/// What a graphics command wrote to.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Written {
    /// The view or template.
    pub view: IdParam,
}

/// Parameters of `archbuilder.view.set_override`; with no graphics the override of the category
/// is removed.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetOverride {
    /// The view, a storey for its default view, or a view template.
    pub view: IdParam,
    /// The category.
    pub category: CategoryParam,
    /// Whether it is drawn.
    #[serde(default)]
    pub visible: Option<bool>,
    /// The color, `#rrggbb`.
    #[serde(default)]
    #[schemars(length(min = 7, max = 7))]
    pub color: Option<String>,
    /// The line weight on the sheet, in millimeters.
    #[serde(default)]
    #[schemars(range(min = 0.01, max = 5.0))]
    pub weight: Option<f64>,
    /// Whether it is drawn faint.
    #[serde(default)]
    pub halftone: Option<bool>,
}

fn set_override(ctx: &mut Context<'_>, p: SetOverride) -> Result<Written> {
    let change = checked(Override {
        visible: p.visible,
        color: p.color,
        weight: p.weight,
        halftone: p.halftone,
    })?;
    let (id, template) = target(ctx, p.view.0)?;
    let (values, at) = list_of(ctx, id, "overrides")?;
    let category = p.category.category();
    let mut list = graphics::read_categories(&values, at);
    list.retain(|(c, _)| *c != category);
    if !change.is_empty() {
        list.push((category, change));
    }
    list.sort_by_key(|(c, _)| *c);
    // A template keeps an empty list: it still sets the overrides of its views, to none.
    let value = (template || !list.is_empty()).then(|| graphics::categories_value(&list));
    write(ctx, id, "overrides", value)?;
    Ok(Written { view: IdParam(id) })
}

/// Parameters of `archbuilder.view.override_elements`: the graphics of single elements in one
/// plan view. With no graphics the elements are shown as their category again.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OverrideElements {
    /// The plan view, or a storey for its default view.
    pub view: IdParam,
    /// The elements; none with `clear` removes every element override of the view.
    #[serde(default)]
    #[schemars(length(max = 1000))]
    pub elements: Vec<IdParam>,
    /// The color, `#rrggbb`.
    #[serde(default)]
    #[schemars(length(min = 7, max = 7))]
    pub color: Option<String>,
    /// The line weight on the sheet, in millimeters.
    #[serde(default)]
    #[schemars(range(min = 0.01, max = 5.0))]
    pub weight: Option<f64>,
    /// Whether they are drawn faint.
    #[serde(default)]
    pub halftone: Option<bool>,
    /// Removes the overrides.
    #[serde(default)]
    pub clear: bool,
}

fn override_elements(ctx: &mut Context<'_>, p: OverrideElements) -> Result<Written> {
    let change = checked(Override {
        visible: None,
        color: p.color,
        weight: p.weight,
        halftone: p.halftone,
    })?;
    if p.clear != change.is_empty() || (!p.clear && p.elements.is_empty()) {
        return Err(Error::new(codes::VALUE_INVALID));
    }
    let (id, template) = target(ctx, p.view.0)?;
    if template {
        return Err(Error::new(codes::KIND_MISMATCH));
    }
    let (values, _) = list_of(ctx, id, "element_overrides")?;
    let chosen: Vec<ObjectId> = p.elements.iter().map(|e| e.0).collect();
    let mut list = graphics::read_elements(&values);
    list.retain(|(e, _)| !(chosen.contains(e) || (p.clear && chosen.is_empty())));
    if !p.clear {
        for element in chosen {
            if spatial::get(ctx.snapshot(), element).is_none() {
                return Err(Error::new(codes::VALUE_INVALID));
            }
            list.push((element, change.clone()));
        }
    }
    let value = (!list.is_empty()).then(|| graphics::elements_value(&list));
    write(ctx, id, "element_overrides", value)?;
    Ok(Written { view: IdParam(id) })
}

/// Parameters of `archbuilder.view.set_filter`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetFilter {
    /// The view, a storey for its default view, or a view template.
    pub view: IdParam,
    /// The filter: its identifier or name.
    #[schemars(length(min = 1, max = 256))]
    pub filter: String,
    /// Whether it is drawn.
    #[serde(default)]
    pub visible: Option<bool>,
    /// The color, `#rrggbb`.
    #[serde(default)]
    #[schemars(length(min = 7, max = 7))]
    pub color: Option<String>,
    /// The line weight on the sheet, in millimeters.
    #[serde(default)]
    #[schemars(range(min = 0.01, max = 5.0))]
    pub weight: Option<f64>,
    /// Whether it is drawn faint.
    #[serde(default)]
    pub halftone: Option<bool>,
    /// Takes the filter off the view.
    #[serde(default)]
    pub remove: bool,
    /// Where the filter stands among the view's filters, 0 the strongest; absent keeps its place,
    /// or puts a new one last.
    #[serde(default)]
    #[schemars(range(max = 63))]
    pub position: Option<usize>,
}

fn set_filter(ctx: &mut Context<'_>, p: SetFilter) -> Result<Written> {
    let change = checked(Override {
        visible: p.visible,
        color: p.color,
        weight: p.weight,
        halftone: p.halftone,
    })?;
    let filter = named(ctx.snapshot(), VIEW_FILTER, &p.filter)?;
    let (id, template) = target(ctx, p.view.0)?;
    let (values, at) = list_of(ctx, id, "filters")?;
    let mut list = graphics::read_filters(&values, at);
    let old = list.iter().position(|(f, _)| *f == filter);
    if let Some(k) = old {
        list.remove(k);
    }
    if !p.remove {
        if list.len() >= graphics::MAX_ENTRIES {
            return Err(Error::new(codes::VALUE_INVALID).with_arg("field", "filter".to_owned()));
        }
        let k = p.position.or(old).unwrap_or(list.len()).min(list.len());
        list.insert(k, (filter, change));
    }
    let value = (template || !list.is_empty()).then(|| graphics::filters_value(&list));
    write(ctx, id, "filters", value)?;
    Ok(Written { view: IdParam(id) })
}

/// The visual style of a 3D view.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StyleParam {
    /// Edges only, all of them.
    Wireframe,
    /// Edges, with faces hiding what lies behind them.
    HiddenLine,
    /// Lit faces.
    Shaded,
    /// Lit faces with their edges.
    ShadedWithEdges,
    /// Unlit faces in their own colors.
    ConsistentColors,
    /// Faces in the light of sun and sky as their materials take it.
    Realistic,
}

impl StyleParam {
    fn style(self) -> VisualStyle {
        match self {
            Self::Wireframe => VisualStyle::Wireframe,
            Self::HiddenLine => VisualStyle::HiddenLine,
            Self::Shaded => VisualStyle::Shaded,
            Self::ShadedWithEdges => VisualStyle::ShadedEdges,
            Self::ConsistentColors => VisualStyle::ConsistentColors,
            Self::Realistic => VisualStyle::Realistic,
        }
    }
}

/// Parameters of `archbuilder.view.set_display`; what is absent stays as it is.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetDisplay {
    /// The 3D view, or a view template.
    pub view: IdParam,
    /// The visual style.
    #[serde(default)]
    pub style: Option<StyleParam>,
    /// Whether consistent colors have edges.
    #[serde(default)]
    pub edges: Option<bool>,
    /// Whether lines and edges are smoothed.
    #[serde(default)]
    pub smooth: Option<bool>,
    /// The transparency of faces in percent.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub transparency: Option<u8>,
    /// The line weight of the silhouettes in millimeters, 0.1 to 3; 0 draws none.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 3.0))]
    pub silhouettes: Option<f64>,
    /// Whether the model casts shadows of the sun.
    #[serde(default)]
    pub shadows: Option<bool>,
    /// Whether corners are darker than open places.
    #[serde(default)]
    pub corners: Option<bool>,
    /// How much far parts fade into the background, in percent; 0 is off.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub fade: Option<u8>,
    /// The depth where fading starts, in percent from the nearest to the farthest point.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub fade_start: Option<u8>,
    /// The depth where fading is strongest, in the same percent.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub fade_end: Option<u8>,
    /// Whether sun and sky light the faces, instead of a light at the eye.
    #[serde(default)]
    pub sunlight: Option<bool>,
    /// The strength of the sun in percent.
    #[serde(default)]
    #[schemars(range(max = 200))]
    pub sun_strength: Option<u8>,
    /// The strength of the light from everywhere else in percent.
    #[serde(default)]
    #[schemars(range(max = 200))]
    pub sky_strength: Option<u8>,
    /// How dark cast shadows are, in percent.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub shadow_strength: Option<u8>,
    /// Degrees north, where the sun shines.
    #[serde(default)]
    #[schemars(range(min = -90.0, max = 90.0))]
    pub latitude: Option<f64>,
    /// Degrees east.
    #[serde(default)]
    #[schemars(range(min = -180.0, max = 180.0))]
    pub longitude: Option<f64>,
    /// The date, `YYYY-MM-DD`.
    #[serde(default)]
    pub date: Option<String>,
    /// The time of the clock, `HH:MM`.
    #[serde(default)]
    pub time: Option<String>,
    /// Hours the clock is ahead of universal time.
    #[serde(default)]
    #[schemars(range(min = -12.0, max = 14.0))]
    pub utc_offset: Option<f64>,
    /// Whether every element is white, like a model of cardboard.
    #[serde(default)]
    pub white: Option<bool>,
    /// How loose the edges are drawn by hand, in percent; 0 draws them straight.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub hand: Option<u8>,
    /// The gap opened between the storeys, in meters; 0 leaves them in place.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 50.0))]
    pub explode_storeys: Option<f64>,
    /// How far ceilings and roofs lift off their storey, in meters.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 50.0))]
    pub explode_tops: Option<f64>,
    /// Whether people and trees stand in the pictures of the view, also on sheets.
    #[serde(default)]
    pub entourage: Option<bool>,
    /// The exposure of the realistic style in percent, 10 to 400; 0 is automatic.
    #[serde(default)]
    #[schemars(range(max = 400))]
    pub exposure: Option<u16>,
}

impl SetDisplay {
    /// `style` and `look` with what the parameters set.
    ///
    /// # Errors
    /// `ab.cmd.value_invalid` with the field that is out of range.
    pub fn apply(&self, style: VisualStyle, mut look: Look) -> Result<(VisualStyle, Look)> {
        let bad = |what: &str| Error::new(codes::VALUE_INVALID).with_arg("field", what.to_owned());
        let new_style = self.style.map_or(style, StyleParam::style);
        // A view that turns realistic gets the light that style starts with.
        if new_style == VisualStyle::Realistic && style != VisualStyle::Realistic {
            look.shadows = true;
            look.corners = true;
        }
        if let Some(exposure) = self.exposure {
            let (min, max) = view_look::EXPOSURE_RANGE;
            look.exposure = match exposure {
                0 => None,
                e if (min..=max).contains(&e) => Some(e),
                _ => return Err(bad("exposure")),
            };
        }
        look.edges = self.edges.unwrap_or(look.edges);
        look.smooth = self.smooth.unwrap_or(look.smooth);
        if let Some(transparency) = self.transparency {
            if transparency > 100 {
                return Err(bad("transparency"));
            }
            look.transparency = transparency;
        }
        if let Some(weight) = self.silhouettes {
            let (min, max) = view_look::SILHOUETTE_RANGE;
            look.silhouettes = match weight {
                0.0 => None,
                w if (min..=max).contains(&w) => Some(w),
                _ => return Err(bad("silhouettes")),
            };
        }
        look.shadows = self.shadows.unwrap_or(look.shadows);
        look.corners = self.corners.unwrap_or(look.corners);
        if self.fade == Some(0) {
            look.fade = None;
        } else if self.fade.is_some() || look.fade.is_some() {
            let old = look.fade.unwrap_or_default();
            let fade = Fade {
                start: self.fade_start.unwrap_or(old.start),
                end: self.fade_end.unwrap_or(old.end),
                strength: self.fade.unwrap_or(old.strength),
            };
            look.fade = Some(fade).filter(|f| f.valid());
            if look.fade.is_none() {
                return Err(bad("fade"));
            }
        }
        look.sunlight = self.sunlight.unwrap_or(look.sunlight);
        let light = &mut look.strengths;
        light.sun = self.sun_strength.unwrap_or(light.sun);
        light.sky = self.sky_strength.unwrap_or(light.sky);
        light.shadow = self.shadow_strength.unwrap_or(light.shadow);
        if !light.valid() {
            return Err(bad("sun_strength"));
        }
        let sun = &mut look.sun;
        sun.latitude = self.latitude.unwrap_or(sun.latitude);
        sun.longitude = self.longitude.unwrap_or(sun.longitude);
        sun.utc_offset = self.utc_offset.unwrap_or(sun.utc_offset);
        if !sun.valid() {
            return Err(bad("latitude"));
        }
        if let Some(text) = &self.date {
            sun.date = sun::parse_date(text).ok_or_else(|| bad("date"))?;
        }
        if let Some(text) = &self.time {
            sun.time = sun::parse_time(text).ok_or_else(|| bad("time"))?;
        }
        look.white = self.white.unwrap_or(look.white);
        look.hand = self.hand.unwrap_or(look.hand);
        if look.hand > 100 {
            return Err(bad("hand"));
        }
        look.entourage = self.entourage.unwrap_or(look.entourage);
        let explode = &mut look.explode;
        explode.storeys = self.explode_storeys.unwrap_or(explode.storeys);
        explode.tops = self.explode_tops.unwrap_or(explode.tops);
        if !explode.valid() {
            return Err(bad("explode_storeys"));
        }
        Ok((new_style, look))
    }
}

fn set_display(ctx: &mut Context<'_>, p: SetDisplay) -> Result<Written> {
    let mismatch = || Error::new(codes::KIND_MISMATCH);
    let id = p.view.0;
    let object = spatial::get(ctx.snapshot(), id).ok_or_else(mismatch)?;
    let mut template = (spatial::type_of(ctx.snapshot(), id).as_deref() == Some(VIEW_TEMPLATE))
        .then(|| Template::from_values(&object.values));
    let (style, look) = match &template {
        Some(t) => t.display().unwrap_or_default(),
        None => view_look::of_view(ctx.snapshot(), &object).ok_or_else(mismatch)?,
    };
    if template.is_none() && graphics::controls(ctx.snapshot(), &object, "style") {
        return Err(Error::new(codes::VIEW_CONTROLLED).with_arg("field", "style".to_owned()));
    }
    let (style, look) = p.apply(style, look)?;
    if let Some(template) = &mut template {
        template.set_display(Some((style, look)));
        write(ctx, id, view_settings::FIELD, template.settings.take())?;
    } else {
        write(ctx, id, "style", Some(Value::Enum(style.code())))?;
        let mut values = object.values.clone();
        let at = archbuilder_model::types::model_view::SETTINGS;
        for (key, value) in look.changes_as(style) {
            let new = view_settings::with(&values, at, key, value.as_deref());
            if let Some(slot) = values.get_mut(at) {
                *slot = new;
            }
        }
        write(
            ctx,
            id,
            view_settings::FIELD,
            values.get(at).cloned().flatten(),
        )?;
    }
    Ok(Written { view: IdParam(id) })
}

/// Parameters of `archbuilder.view.set_presentation`: how a section or an elevation is drawn to be
/// shown; what is absent stays as it is.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetPresentation {
    /// The section or elevation.
    pub view: IdParam,
    /// The line weight around the building at 1:100 in millimeters, 0.1 to 3; 0 draws none.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 3.0))]
    pub outline: Option<f64>,
    /// Whether what stands before a face throws a shadow on it.
    #[serde(default)]
    pub shadows: Option<bool>,
    /// How dark the shadows are, in percent.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub shadow_strength: Option<u8>,
    /// How much far lines fade, in percent; 0 is off.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub fade: Option<u8>,
    /// The depth where fading starts, in percent from the nearest to the farthest surface.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub fade_start: Option<u8>,
    /// The depth where fading is strongest, in the same percent.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub fade_end: Option<u8>,
    /// Whether the shadows are those of the sun at the place, date and time; otherwise the light
    /// falls from the upper left at 45 degrees on every side of the building.
    #[serde(default)]
    pub sun: Option<bool>,
    /// Degrees north, where the sun shines.
    #[serde(default)]
    #[schemars(range(min = -90.0, max = 90.0))]
    pub latitude: Option<f64>,
    /// Degrees east.
    #[serde(default)]
    #[schemars(range(min = -180.0, max = 180.0))]
    pub longitude: Option<f64>,
    /// The date, `YYYY-MM-DD`.
    #[serde(default)]
    pub date: Option<String>,
    /// The time of the clock, `HH:MM`.
    #[serde(default)]
    pub time: Option<String>,
    /// Hours the clock is ahead of universal time.
    #[serde(default)]
    #[schemars(range(min = -12.0, max = 14.0))]
    pub utc_offset: Option<f64>,
}

fn set_presentation(ctx: &mut Context<'_>, p: SetPresentation) -> Result<Written> {
    let mismatch = || Error::new(codes::KIND_MISMATCH);
    let id = p.view.0;
    let object = spatial::get(ctx.snapshot(), id).ok_or_else(mismatch)?;
    let old = view_look::drawn(ctx.snapshot(), &object).ok_or_else(mismatch)?;
    if graphics::controls(ctx.snapshot(), &object, "style") {
        return Err(Error::new(codes::VIEW_CONTROLLED).with_arg("field", "style".to_owned()));
    }
    let set: SetDisplay = SetDisplay {
        view: p.view,
        style: None,
        edges: None,
        smooth: None,
        transparency: None,
        silhouettes: p.outline,
        shadows: p.shadows,
        corners: None,
        fade: p.fade,
        fade_start: p.fade_start,
        fade_end: p.fade_end,
        sunlight: p.sun,
        sun_strength: None,
        sky_strength: None,
        shadow_strength: p.shadow_strength,
        latitude: p.latitude,
        longitude: p.longitude,
        date: p.date,
        time: p.time,
        utc_offset: p.utc_offset,
        white: None,
        hand: None,
        explode_storeys: None,
        explode_tops: None,
        entourage: None,
        exposure: None,
    };
    let (_, look) = set.apply(VisualStyle::default(), old.look())?;
    let new = view_look::Drawn::of(&look);
    let at = archbuilder_model::types::model_view::SETTINGS;
    let mut values = object.values.clone();
    for (key, value) in new.changes() {
        let new = view_settings::with(&values, at, key, value.as_deref());
        if let Some(slot) = values.get_mut(at) {
            *slot = new;
        }
    }
    write(
        ctx,
        id,
        view_settings::FIELD,
        values.get(at).cloned().flatten(),
    )?;
    Ok(Written { view: IdParam(id) })
}

/// Parameters of `archbuilder.view.displace`: where a 3D view draws elements, away from their
/// place. The model does not change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Displace {
    /// The 3D view.
    pub view: IdParam,
    /// The elements; none takes back everything the view moved.
    #[serde(default)]
    #[schemars(length(max = 1000))]
    pub elements: Vec<IdParam>,
    /// How far they are drawn from their place, `[x, y, z]` in meters; without it they are drawn
    /// in place again.
    #[serde(default)]
    pub offset: [f64; 3],
}

fn displace(ctx: &mut Context<'_>, p: Displace) -> Result<Written> {
    let bad = |what: &str| Error::new(codes::VALUE_INVALID).with_arg("field", what.to_owned());
    let id = p.view.0;
    let object = spatial::get(ctx.snapshot(), id)
        .filter(|o| view_look::of_view(ctx.snapshot(), o).is_some())
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
    let zero = p.offset.iter().all(|v| *v == 0.0);
    if !p.offset.iter().all(|v| v.abs() <= explode::MAX_MOVE) || (p.elements.is_empty() && !zero) {
        return Err(bad("offset"));
    }
    let mut moved = explode::moved(&object.values);
    moved.retain(|e, _| !p.elements.is_empty() && spatial::get(ctx.snapshot(), *e).is_some());
    for IdParam(element) in &p.elements {
        if !spatial::type_of(ctx.snapshot(), *element).is_some_and(|k| types::is_element(&k)) {
            return Err(bad("elements"));
        }
        if zero {
            moved.remove(element);
        } else {
            moved.insert(*element, p.offset);
        }
    }
    let field = explode::with_moved(&object.values, &moved).ok_or_else(|| bad("elements"))?;
    write(ctx, id, view_settings::FIELD, field)?;
    Ok(Written { view: IdParam(id) })
}

/// Parameters of `archbuilder.view_filter.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateFilter {
    /// The name.
    #[schemars(length(min = 1, max = 256))]
    pub name: String,
    /// The categories the filter looks at.
    #[schemars(length(min = 1, max = 19))]
    pub categories: Vec<CategoryParam>,
    /// The rule, a formula that is true for the elements picked: it reads `name`, `type`, the
    /// fields of the element and of its type, and parameters by their identifiers. Either this or
    /// `conditions`.
    #[serde(default)]
    #[schemars(length(min = 1, max = 2048))]
    pub rule: Option<String>,
    /// The conditions the elements picked meet, in place of a rule.
    #[serde(default)]
    pub conditions: Option<ConditionsParam>,
}

/// A test of a condition.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TestParam {
    /// Equal; texts without regard to capitals.
    Is,
    /// Not equal.
    IsNot,
    /// A text with the value in it.
    Contains,
    /// A text without the value in it.
    Lacks,
    /// A text that begins with the value.
    Begins,
    /// A text that ends with the value.
    Ends,
    /// A number above the value.
    More,
    /// A number of the value or above.
    AtLeast,
    /// A number below the value.
    Less,
    /// A number of the value or below.
    AtMost,
    /// The element has the field, and not empty.
    Filled,
    /// The element lacks the field, or it is empty.
    Empty,
}

/// A condition on one field.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConditionParam {
    /// `name`, `type`, a field of the element or its type, or the identifier of a parameter.
    #[schemars(length(min = 1, max = 200))]
    pub field: String,
    /// The test.
    pub test: TestParam,
    /// A text, a number in SI units with a decimal point, or `true` or `false`.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub value: String,
}

/// Conditions joined by all or any, which count as one.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GroupParam {
    /// Whether one of them is enough.
    #[serde(default)]
    pub any: bool,
    /// The conditions.
    #[schemars(length(min = 1, max = 100))]
    pub conditions: Vec<ConditionParam>,
}

/// The conditions of a filter.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConditionsParam {
    /// Whether one of the conditions and groups is enough.
    #[serde(default)]
    pub any: bool,
    /// The conditions outside the groups.
    #[serde(default)]
    #[schemars(length(max = 100))]
    pub conditions: Vec<ConditionParam>,
    /// Groups of conditions.
    #[serde(default)]
    #[schemars(length(max = 100))]
    pub groups: Vec<GroupParam>,
}

impl ConditionsParam {
    /// The text a filter keeps.
    fn text(self) -> Result<String> {
        let one = |c: ConditionParam| Condition {
            field: c.field.trim().to_owned(),
            test: match c.test {
                TestParam::Is => Test::Is,
                TestParam::IsNot => Test::IsNot,
                TestParam::Contains => Test::Contains,
                TestParam::Lacks => Test::Lacks,
                TestParam::Begins => Test::Begins,
                TestParam::Ends => Test::Ends,
                TestParam::More => Test::More,
                TestParam::AtLeast => Test::AtLeast,
                TestParam::Less => Test::Less,
                TestParam::AtMost => Test::AtMost,
                TestParam::Filled => Test::Filled,
                TestParam::Empty => Test::Empty,
            },
            value: c.value,
        };
        let all = |list: Vec<ConditionParam>| list.into_iter().map(one).collect();
        let groups = self.groups.into_iter().map(|g| Group {
            any: g.any,
            conditions: all(g.conditions),
        });
        Conditions {
            any: self.any,
            groups: groups.collect(),
            conditions: all(self.conditions),
        }
        .text()
        .ok_or_else(|| Error::new(codes::VALUE_INVALID).with_arg("field", "conditions".to_owned()))
    }
}

/// The rule of a filter that goes by its conditions.
const BY_CONDITIONS: &str = "true";

/// What `archbuilder.view_filter.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FilterMade {
    /// The filter.
    pub filter: IdParam,
}

fn categories_text(list: &[CategoryParam]) -> String {
    let mut categories: Vec<Category> = list.iter().map(|c| c.category()).collect();
    categories.sort_unstable();
    categories.dedup();
    graphics::categories_text(&categories)
}

/// The rule of a filter, refused with its parse error.
fn rule_text(rule: &str) -> Result<String> {
    Ok(archbuilder_model::expr::Formula::new(rule, None)?
        .text()
        .to_owned())
}

fn create_filter(ctx: &mut Context<'_>, p: CreateFilter) -> Result<FilterMade> {
    let owner = project_of(ctx.snapshot());
    let (rule, conditions) = match (p.rule, p.conditions) {
        (Some(rule), None) => (rule_text(&rule)?, None),
        (None, Some(rows)) => (BY_CONDITIONS.to_owned(), Some(Value::String(rows.text()?))),
        _ => return Err(Error::new(codes::VALUE_INVALID).with_arg("field", "rule".to_owned())),
    };
    let values = vec![
        Some(Value::String(p.name.trim().to_owned())),
        Some(Value::String(categories_text(&p.categories))),
        Some(Value::String(rule)),
        conditions,
    ];
    let id = create(ctx, VIEW_FILTER, owner, values)?;
    ensure_valid(ctx)?;
    Ok(FilterMade {
        filter: IdParam(id),
    })
}

/// Parameters of `archbuilder.view_filter.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeFilter {
    /// The filter: its identifier or name.
    #[schemars(length(min = 1, max = 256))]
    pub filter: String,
    /// A new name.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// New categories.
    #[serde(default)]
    #[schemars(length(min = 1, max = 19))]
    pub categories: Option<Vec<CategoryParam>>,
    /// A new rule, in place of the rule or the conditions it had.
    #[serde(default)]
    #[schemars(length(min = 1, max = 2048))]
    pub rule: Option<String>,
    /// New conditions, in place of the rule or the conditions it had.
    #[serde(default)]
    pub conditions: Option<ConditionsParam>,
}

fn change_filter(ctx: &mut Context<'_>, p: ChangeFilter) -> Result<()> {
    let id = named(ctx.snapshot(), VIEW_FILTER, &p.filter)?;
    let object = expect(ctx.snapshot(), id, VIEW_FILTER)?;
    let rows = p.conditions.map(ConditionsParam::text).transpose()?;
    let rule = match (&rows, p.rule.as_deref()) {
        (Some(_), Some(_)) => {
            return Err(Error::new(codes::VALUE_INVALID).with_arg("field", "rule".to_owned()));
        }
        (Some(_), None) => Some(BY_CONDITIONS.to_owned()),
        (None, rule) => rule.map(rule_text).transpose()?,
    };
    // A new rule takes the conditions away.
    let old = archbuilder_model::types::text(&object.values, filter_field::CONDITIONS);
    if rule.is_some() && old != rows.as_deref() {
        let value = rows.map(Value::String);
        ctx.txn()?.modify(id, FieldPath::new("conditions"), value)?;
    }
    for (at, field, value) in [
        (
            filter_field::NAME,
            "name",
            p.name.map(|n| n.trim().to_owned()),
        ),
        (
            filter_field::CATEGORIES,
            "categories",
            p.categories.as_deref().map(categories_text),
        ),
        (filter_field::RULE, "rule", rule),
    ] {
        if let Some(value) = value
            && archbuilder_model::types::text(&object.values, at) != Some(value.as_str())
        {
            ctx.txn()?
                .modify(id, FieldPath::new(field), Some(Value::String(value)))?;
        }
    }
    ensure_valid(ctx)
}

/// Parameters of `archbuilder.view_filter.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteFilter {
    /// The filter: its identifier or name.
    #[schemars(length(min = 1, max = 256))]
    pub filter: String,
}

/// Deletes the record `id`; references to it are cleared.
fn delete(ctx: &mut Context<'_>, id: ObjectId) -> Result<()> {
    let limits = *ctx.limits();
    let txn = ctx.txn()?;
    txn.delete(id)?;
    txn.apply_delete_rules(&limits)?;
    ensure_valid(ctx)
}

fn delete_filter(ctx: &mut Context<'_>, p: DeleteFilter) -> Result<()> {
    let id = named(ctx.snapshot(), VIEW_FILTER, &p.filter)?;
    delete(ctx, id)
}

/// The part of a view's settings a template sets.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    /// The scale.
    Scale,
    /// The detail level.
    Detail,
    /// Which categories are drawn.
    Visibility,
    /// The category overrides.
    Overrides,
    /// The filters.
    Filters,
    /// The visual style and the display of 3D views.
    Display,
}

/// The detail level of a template.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DetailParam {
    /// One body per element.
    Coarse,
    /// Layers.
    Medium,
    /// Layers and parts.
    Fine,
}

/// Parameters of `archbuilder.view_template.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateTemplate {
    /// The name.
    #[schemars(length(min = 1, max = 256))]
    pub name: String,
    /// The view whose settings the template takes; a new plan view's without one.
    #[serde(default)]
    pub view: Option<IdParam>,
    /// What the template sets; everything without.
    #[serde(default)]
    #[schemars(length(max = 6))]
    pub controls: Option<Vec<Control>>,
}

/// What `archbuilder.view_template.create` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TemplateMade {
    /// The template.
    pub template: IdParam,
}

/// The settings of the view `id` as a template that sets everything.
fn template_of_view(snapshot: &Snapshot, id: ObjectId) -> Result<Template> {
    let mismatch = || Error::new(codes::KIND_MISMATCH);
    let object = spatial::get(snapshot, id).ok_or_else(mismatch)?;
    let (scale, detail, hidden) = match spatial::type_of(snapshot, id).as_deref() {
        Some(MODEL_VIEW) => {
            let v =
                archbuilder_model::model_view::effective(snapshot, &object).ok_or_else(mismatch)?;
            let hidden: Vec<Category> =
                Category::ALL.into_iter().filter(|c| !v.shows(*c)).collect();
            (v.scale, v.detail, hidden)
        }
        _ => {
            let v = view::settings_of(snapshot, &object).ok_or_else(mismatch)?;
            let hidden = Category::ALL.into_iter().filter(|c| !v.shows(*c)).collect();
            (v.scale, v.detail, hidden)
        }
    };
    let graphics = graphics::of_view(snapshot, &object);
    let mut template = Template {
        name: String::new(),
        scale: Some(scale),
        detail: Some(detail),
        hidden: Some(hidden),
        overrides: Some(graphics.categories),
        filters: Some(graphics.filters),
        settings: None,
    };
    // A drawing has no display to take: its template leaves that of 3D views alone.
    let display = view_look::of_view(snapshot, &object).or_else(|| {
        let drawn = view_look::drawn(snapshot, &object).filter(|d| !d.plain())?;
        Some((VisualStyle::default(), drawn.look()))
    });
    template.set_display(display);
    Ok(template)
}

fn create_template(ctx: &mut Context<'_>, p: CreateTemplate) -> Result<TemplateMade> {
    let mut template = match p.view {
        Some(IdParam(id)) => template_of_view(ctx.snapshot(), id)?,
        None => {
            let v = view::PlanView::new("");
            Template {
                name: String::new(),
                scale: Some(v.scale),
                detail: Some(v.detail),
                hidden: Some(Category::ALL.into_iter().filter(|c| !v.shows(*c)).collect()),
                overrides: Some(Vec::new()),
                filters: Some(Vec::new()),
                settings: None,
            }
        }
    };
    p.name.trim().clone_into(&mut template.name);
    if let Some(controls) = p.controls {
        let has = |c| controls.contains(&c);
        template.scale = template.scale.filter(|_| has(Control::Scale));
        template.detail = template.detail.filter(|_| has(Control::Detail));
        template.hidden = template.hidden.filter(|_| has(Control::Visibility));
        template.overrides = template.overrides.filter(|_| has(Control::Overrides));
        template.filters = template.filters.filter(|_| has(Control::Filters));
        if !has(Control::Display) {
            template.set_display(None);
        }
    }
    let owner = project_of(ctx.snapshot());
    let id = create(ctx, VIEW_TEMPLATE, owner, template.values())?;
    ensure_valid(ctx)?;
    Ok(TemplateMade {
        template: IdParam(id),
    })
}

/// Parameters of `archbuilder.view_template.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeTemplate {
    /// The template: its identifier or name.
    #[schemars(length(min = 1, max = 256))]
    pub template: String,
    /// A new name.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// The scale denominator the template sets.
    #[serde(default)]
    #[schemars(range(min = 1.0, max = 10000.0))]
    pub scale: Option<f64>,
    /// The detail level the template sets.
    #[serde(default)]
    pub detail: Option<DetailParam>,
    /// The categories the template hides.
    #[serde(default)]
    #[schemars(length(max = 19))]
    pub hidden: Option<Vec<CategoryParam>>,
    /// What the template stops setting.
    #[serde(default)]
    #[schemars(length(max = 6))]
    pub release: Vec<Control>,
}

fn change_template(ctx: &mut Context<'_>, p: ChangeTemplate) -> Result<()> {
    let id = named(ctx.snapshot(), VIEW_TEMPLATE, &p.template)?;
    let object = expect(ctx.snapshot(), id, VIEW_TEMPLATE)?;
    let mut template = Template::from_values(&object.values);
    if let Some(name) = p.name {
        name.trim().clone_into(&mut template.name);
    }
    if let Some(scale) = p.scale {
        let (min, max) = archbuilder_model::types::VIEW_SCALE_RANGE;
        if !(min..=max).contains(&scale) {
            return Err(Error::new(codes::VALUE_INVALID).with_arg("field", "scale".to_owned()));
        }
        template.scale = Some(scale);
    }
    if let Some(detail) = p.detail {
        template.detail = Some(match detail {
            DetailParam::Coarse => Detail::Coarse,
            DetailParam::Medium => Detail::Medium,
            DetailParam::Fine => Detail::Fine,
        });
    }
    if let Some(hidden) = p.hidden {
        template.hidden = Some(hidden.into_iter().map(CategoryParam::category).collect());
    }
    for control in p.release {
        match control {
            Control::Scale => template.scale = None,
            Control::Detail => template.detail = None,
            Control::Visibility => template.hidden = None,
            Control::Overrides => template.overrides = None,
            Control::Filters => template.filters = None,
            Control::Display => template.set_display(None),
        }
    }
    let names: Vec<String> = ctx
        .snapshot()
        .registry()
        .get(VIEW_TEMPLATE)
        .map(|d| d.schema.fields.iter().map(|f| f.name.clone()).collect())
        .unwrap_or_default();
    for (at, (value, name)) in template.values().into_iter().zip(&names).enumerate() {
        if object.values.get(at).cloned().flatten() != value {
            ctx.txn()?
                .modify(id, FieldPath::new(name.as_str()), value)?;
        }
    }
    ensure_valid(ctx)
}

/// Parameters of `archbuilder.view_template.apply`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApplyTemplate {
    /// The views, or storeys for their default views.
    #[schemars(length(min = 1, max = 1000))]
    pub views: Vec<IdParam>,
    /// The template: its identifier or name; absent frees the views.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub template: Option<String>,
}

/// What `archbuilder.view_template.apply` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Applied {
    /// The views changed.
    pub views: usize,
}

fn apply_template(ctx: &mut Context<'_>, p: ApplyTemplate) -> Result<Applied> {
    let template = p
        .template
        .as_deref()
        .map(|t| named(ctx.snapshot(), VIEW_TEMPLATE, t))
        .transpose()?;
    let mut changed = 0;
    for IdParam(view) in p.views {
        let (id, is_template) = target(ctx, view)?;
        if is_template {
            return Err(Error::new(codes::KIND_MISMATCH));
        }
        let object =
            spatial::get(ctx.snapshot(), id).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let key = spatial::type_of(ctx.snapshot(), id).unwrap_or_default();
        let [at, ..] = graphics::slots(&key).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let value = template.map(Value::Reference);
        if object.values.get(at).cloned().flatten() != value {
            ctx.txn()?.modify(id, FieldPath::new("template"), value)?;
            changed += 1;
        }
        // The template the view only tried gives way to the one it gets.
        if graphics::tried(ctx.snapshot(), &key, &object.values).is_some() {
            crate::view::set_setting(ctx, id, graphics::TRIED, None)?;
        }
    }
    ensure_valid(ctx)?;
    Ok(Applied { views: changed })
}

/// Parameters of `archbuilder.view_template.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteTemplate {
    /// The template: its identifier or name.
    #[schemars(length(min = 1, max = 256))]
    pub template: String,
}

fn delete_template(ctx: &mut Context<'_>, p: DeleteTemplate) -> Result<()> {
    let id = named(ctx.snapshot(), VIEW_TEMPLATE, &p.template)?;
    delete(ctx, id)
}

/// Parameters of `archbuilder.object_style.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetStyle {
    /// The category.
    pub category: CategoryParam,
    /// The color, `#rrggbb`; with no color and no weight the style is removed.
    #[serde(default)]
    #[schemars(length(min = 7, max = 7))]
    pub color: Option<String>,
    /// The line weight on the sheet, in millimeters.
    #[serde(default)]
    #[schemars(range(min = 0.01, max = 5.0))]
    pub weight: Option<f64>,
}

fn set_style(ctx: &mut Context<'_>, p: SetStyle) -> Result<()> {
    let change = checked(Override {
        color: p.color,
        weight: p.weight,
        ..Override::default()
    })?;
    let key = p.category.category().key();
    let existing = spatial::objects(ctx.snapshot(), OBJECT_STYLE)
        .into_iter()
        .find(|o| archbuilder_model::types::text(&o.values, style_field::CATEGORY) == Some(key));
    let color = change.color.map(Value::String);
    let weight = change.weight.map(Value::F64);
    match existing {
        Some(old) if color.is_none() && weight.is_none() => delete(ctx, old.id),
        Some(old) => {
            for (at, field, value) in [
                (style_field::COLOR, "color", color),
                (style_field::WEIGHT, "weight", weight),
            ] {
                if old.values.get(at).cloned().flatten() != value {
                    ctx.txn()?.modify(old.id, FieldPath::new(field), value)?;
                }
            }
            ensure_valid(ctx)
        }
        None if color.is_none() && weight.is_none() => Ok(()),
        None => {
            let owner = project_of(ctx.snapshot());
            let values = vec![Some(Value::String(key.to_owned())), color, weight];
            create(ctx, OBJECT_STYLE, owner, values)?;
            ensure_valid(ctx)
        }
    }
}

fn spec<P, R, F>(id: &str, label: Msg, description: Msg, run: F) -> CommandSpec
where
    P: serde::de::DeserializeOwned + JsonSchema,
    R: Serialize + JsonSchema,
    F: Fn(&mut Context<'_>, P) -> Result<R> + Send + Sync + 'static,
{
    CommandSpec::new(id, label.message_id, description.message_id, run)
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(spec(
        SET_OVERRIDE,
        Msg {
            message_id: "ab-cmd-view-override-label",
        },
        Msg {
            message_id: "ab-cmd-view-override-description",
        },
        set_override,
    ))?;
    registry.register(spec(
        OVERRIDE_ELEMENTS,
        Msg {
            message_id: "ab-cmd-view-override-elements-label",
        },
        Msg {
            message_id: "ab-cmd-view-override-elements-description",
        },
        override_elements,
    ))?;
    registry.register(spec(
        SET_FILTER,
        Msg {
            message_id: "ab-cmd-view-filter-apply-label",
        },
        Msg {
            message_id: "ab-cmd-view-filter-apply-description",
        },
        set_filter,
    ))?;
    registry.register(spec(
        SET_DISPLAY,
        Msg {
            message_id: "ab-cmd-view-display-label",
        },
        Msg {
            message_id: "ab-cmd-view-display-description",
        },
        set_display,
    ))?;
    registry.register(spec(
        SET_PRESENTATION,
        Msg {
            message_id: "ab-cmd-view-presentation-label",
        },
        Msg {
            message_id: "ab-cmd-view-presentation-description",
        },
        set_presentation,
    ))?;
    registry.register(spec(
        DISPLACE,
        Msg {
            message_id: "ab-cmd-view-displace-label",
        },
        Msg {
            message_id: "ab-cmd-view-displace-description",
        },
        displace,
    ))?;
    registry.register(spec(
        FILTER_CREATE,
        Msg {
            message_id: "ab-cmd-filter-create-label",
        },
        Msg {
            message_id: "ab-cmd-filter-create-description",
        },
        create_filter,
    ))?;
    registry.register(spec(
        FILTER_SET,
        Msg {
            message_id: "ab-cmd-filter-set-label",
        },
        Msg {
            message_id: "ab-cmd-filter-set-description",
        },
        change_filter,
    ))?;
    registry.register(spec(
        FILTER_DELETE,
        Msg {
            message_id: "ab-cmd-filter-delete-label",
        },
        Msg {
            message_id: "ab-cmd-filter-delete-description",
        },
        delete_filter,
    ))?;
    register_templates(registry)
}

fn register_templates(registry: &mut Registry) -> Result<()> {
    registry.register(spec(
        TEMPLATE_CREATE,
        Msg {
            message_id: "ab-cmd-template-create-label",
        },
        Msg {
            message_id: "ab-cmd-template-create-description",
        },
        create_template,
    ))?;
    registry.register(spec(
        TEMPLATE_SET,
        Msg {
            message_id: "ab-cmd-template-set-label",
        },
        Msg {
            message_id: "ab-cmd-template-set-description",
        },
        change_template,
    ))?;
    registry.register(spec(
        TEMPLATE_APPLY,
        Msg {
            message_id: "ab-cmd-template-apply-label",
        },
        Msg {
            message_id: "ab-cmd-template-apply-description",
        },
        apply_template,
    ))?;
    registry.register(spec(
        TEMPLATE_DELETE,
        Msg {
            message_id: "ab-cmd-template-delete-label",
        },
        Msg {
            message_id: "ab-cmd-template-delete-description",
        },
        delete_template,
    ))?;
    registry.register(spec(
        STYLE_SET,
        Msg {
            message_id: "ab-cmd-style-set-label",
        },
        Msg {
            message_id: "ab-cmd-style-set-description",
        },
        set_style,
    ))?;
    Ok(())
}
