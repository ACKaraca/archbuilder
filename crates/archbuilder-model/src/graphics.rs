//! View graphics: object styles, per category overrides of one view, rule filters and view
//! templates, and how they combine into the overrides of a drawing.
//!
//! For one field of one element the first of these that sets it wins: the view's hiding of the
//! element or of its category, the view's filters (the first one in the list first), the view's
//! category override, the object style of the category. A view with a template takes from the
//! template what the template sets, instead of its own.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arc_base::id::Identifier as _;
use arc_base::{Color, ObjectId};
use arc_doc::{ColorValue, Object, Snapshot, Value};
use arc_solve::Value as SolveValue;
use arc_view::{GraphicOverride, Overrides};

use crate::expr::{DataType, Evaluated, Formula};
use crate::filter_rule::Conditions;
use crate::model_view::VisualStyle;
use crate::types::{self, OBJECT_STYLE, VIEW_FILTER, VIEW_TEMPLATE};
use crate::view::{Category, Detail};
use crate::view_look::{self, Look};
use crate::{element_type, parameter, spatial, variable, view_settings};

/// The most overrides or filters of one view, template or filter list.
pub const MAX_ENTRIES: usize = 64;
/// The longest rule of a filter, in bytes.
pub const MAX_RULE: usize = 2048;
/// The line weights an override may set, in millimeters.
pub const WEIGHT_RANGE: (f64, f64) = (0.01, 5.0);

/// Field positions of `archbuilder.view_filter`.
pub mod filter_field {
    /// The name.
    pub const NAME: usize = 0;
    /// The category keys, separated by commas.
    pub const CATEGORIES: usize = 1;
    /// The rule.
    pub const RULE: usize = 2;
    /// The conditions ([`crate::filter_rule`]), as text, which come before the rule; a late field.
    pub const CONDITIONS: usize = 3;
}

/// Field positions of `archbuilder.view_template`. A field that is absent is not controlled by
/// the template.
pub mod template_field {
    /// The name.
    pub const NAME: usize = 0;
    /// The scale denominator.
    pub const SCALE: usize = 1;
    /// The detail level.
    pub const DETAIL: usize = 2;
    /// The hidden category keys, separated by commas.
    pub const HIDDEN: usize = 3;
    /// The category overrides.
    pub const OVERRIDES: usize = 4;
    /// The filters with their overrides.
    pub const FILTERS: usize = 5;
    /// Named settings (see [`crate::view_settings`]); appended in schema 1.1.
    pub const SETTINGS: usize = 6;
}

/// Field positions of `archbuilder.object_style`.
pub mod style_field {
    /// The category key.
    pub const CATEGORY: usize = 0;
    /// The color.
    pub const COLOR: usize = 1;
    /// The line weight.
    pub const WEIGHT: usize = 2;
}

/// What an override changes; `None` keeps what lies below.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Override {
    /// Whether it is drawn.
    pub visible: Option<bool>,
    /// The color as `#rrggbb`.
    pub color: Option<String>,
    /// The line weight on the sheet, in millimeters.
    pub weight: Option<f64>,
    /// Whether it is drawn faint.
    pub halftone: Option<bool>,
}

coded! {
    /// How the lines of a category are broken in a view.
    LineType {
        /// As the drawing breaks them: overhead lines are dashed, all others run through.
        #[default]
        Usual = 0, "usual";
        /// Dashes.
        Dashed = 1, "dashed";
        /// Short strokes close together.
        Dotted = 2, "dotted";
        /// A long dash and a short one in turn.
        DashDot = 3, "dash_dot";
    }
}

/// The lengths of the overhead dashes and their gaps on the sheet, in meters.
const OVERHEAD: &[f64] = &[0.003, 0.0015];

impl LineType {
    /// The lengths of the strokes and the gaps in turn, in meters on the sheet; empty for lines
    /// that run through.
    #[must_use]
    pub const fn lengths(self) -> &'static [f64] {
        match self {
            Self::Usual => &[],
            Self::Dashed => OVERHEAD,
            Self::Dotted => &[0.0005, 0.001],
            Self::DashDot => &[0.006, 0.0015, 0.001, 0.0015],
        }
    }

    /// The setting of a view that holds the line type of `category`.
    #[must_use]
    pub fn setting(category: Category) -> String {
        format!("line.{}", category.key())
    }

    /// The line type the view record `view` gives to `category`.
    #[must_use]
    pub fn of(snapshot: &Snapshot, view: &Object, category: Category) -> Self {
        spatial::type_of(snapshot, view.id)
            .and_then(|key| view_settings::slot(&key))
            .and_then(|at| view_settings::get(&view.values, at, &Self::setting(category)))
            .and_then(|name| Self::ALL.into_iter().find(|t| t.name() == name))
            .unwrap_or_default()
    }

    /// What names the line type in a drawing.
    pub(crate) fn id(self) -> ObjectId {
        ObjectId::from_u128(u128::from(self.code()))
    }

    /// The lengths of the strokes and gaps of `primitive`, whose class is overhead or not.
    #[must_use]
    pub fn of_primitive(
        primitive: &arc_draft::display::Primitive,
        overhead: bool,
    ) -> &'static [f64] {
        let own = primitive.linetype.as_ref().and_then(|t| t.value);
        match Self::ALL.into_iter().find(|t| Some(t.id()) == own) {
            Some(own) => own.lengths(),
            None if overhead => OVERHEAD,
            None => &[],
        }
    }
}

/// The setting of a view that holds how far one sees through the elements of `category` in 3D.
#[must_use]
pub fn transparency_setting(category: Category) -> String {
    format!("alpha.{}", category.key())
}

/// How far one sees through the elements of `category` in the 3D view `view`, in percent.
#[must_use]
pub fn transparency(snapshot: &Snapshot, view: &Object, category: Category) -> u8 {
    spatial::type_of(snapshot, view.id)
        .and_then(|key| view_settings::slot(&key))
        .and_then(|at| view_settings::get(&view.values, at, &transparency_setting(category)))
        .and_then(|v| v.parse::<u8>().ok())
        .map_or(0, |v| v.min(100))
}

/// The components of a `#rrggbb` color; `None` for anything else.
#[must_use]
pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let at = |k: usize| u8::from_str_radix(hex.get(k..k + 2)?, 16).ok();
    Some([at(0)?, at(2)?, at(4)?])
}

impl Override {
    /// Whether it changes nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The overrides of the drawing this stands for.
    #[must_use]
    pub fn graphic(&self) -> GraphicOverride {
        let mut out = GraphicOverride::default();
        out.visible = self.visible;
        out.color = self
            .color
            .as_deref()
            .and_then(parse_color)
            .map(|[r, g, b]| ColorValue {
                rgba: Color::from_srgb8([r, g, b, 255]),
                source: None,
            });
        out.lineweight = self.weight.map(Some);
        out.halftone = self.halftone;
        out
    }

    /// The four record values, in field order: visible, color, weight, halftone.
    fn values(&self) -> [Option<Value>; 4] {
        [
            self.visible.map(Value::Bool),
            self.color.clone().map(Value::String),
            self.weight.map(Value::F64),
            self.halftone.map(Value::Bool),
        ]
    }

    fn read(record: &[Option<Value>]) -> Self {
        let flag = |at: usize| match record.get(at) {
            Some(Some(Value::Bool(b))) => Some(*b),
            _ => None,
        };
        Self {
            visible: flag(0),
            color: types::text(record, 1).map(str::to_owned),
            weight: match record.get(2) {
                Some(Some(Value::F64(w))) if w.is_finite() => {
                    Some(w.clamp(WEIGHT_RANGE.0, WEIGHT_RANGE.1))
                }
                _ => None,
            },
            halftone: flag(3),
        }
    }
}

fn entries(values: &[Option<Value>], at: usize) -> impl Iterator<Item = &[Option<Value>]> {
    let items = match values.get(at) {
        Some(Some(Value::List(items))) => items.as_slice(),
        _ => &[],
    };
    items.iter().take(MAX_ENTRIES).filter_map(|i| match i {
        Value::Record(r) => Some(r.as_slice()),
        _ => None,
    })
}

/// The category overrides stored in the list field `values[at]`.
#[must_use]
pub fn read_categories(values: &[Option<Value>], at: usize) -> Vec<(Category, Override)> {
    entries(values, at)
        .filter_map(|r| {
            let category = category_of(types::text(r, 0)?)?;
            Some((category, Override::read(r.get(1..).unwrap_or_default())))
        })
        .collect()
}

/// The list value of category overrides.
#[must_use]
pub fn categories_value(list: &[(Category, Override)]) -> Value {
    Value::List(
        list.iter()
            .take(MAX_ENTRIES)
            .map(|(c, o)| {
                let mut r = vec![Some(Value::String(c.key().to_owned()))];
                r.extend(o.values());
                Value::Record(r)
            })
            .collect(),
    )
}

/// The filters stored in the list field `values[at]`, in order.
#[must_use]
pub fn read_filters(values: &[Option<Value>], at: usize) -> Vec<(ObjectId, Override)> {
    entries(values, at)
        .filter_map(|r| match r.first() {
            Some(Some(Value::Reference(id))) => {
                Some((*id, Override::read(r.get(1..).unwrap_or_default())))
            }
            _ => None,
        })
        .collect()
}

/// The list value of filters with their overrides.
#[must_use]
pub fn filters_value(list: &[(ObjectId, Override)]) -> Value {
    Value::List(
        list.iter()
            .take(MAX_ENTRIES)
            .map(|(id, o)| {
                let mut r = vec![Some(Value::Reference(*id))];
                r.extend(o.values());
                Value::Record(r)
            })
            .collect(),
    )
}

/// The category whose key is `key`.
#[must_use]
pub fn category_of(key: &str) -> Option<Category> {
    Category::ALL.into_iter().find(|c| c.key() == key)
}

/// The categories named in a comma separated list of keys.
#[must_use]
pub fn categories_of(text: &str) -> Vec<Category> {
    text.split(',')
        .filter_map(|k| category_of(k.trim()))
        .collect()
}

/// The comma separated keys of `categories`.
#[must_use]
pub fn categories_text(categories: &[Category]) -> String {
    let keys: Vec<&str> = categories.iter().map(|c| c.key()).collect();
    keys.join(",")
}

/// What a view template controls.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Template {
    /// The name.
    pub name: String,
    /// The scale denominator.
    pub scale: Option<f64>,
    /// The detail level.
    pub detail: Option<Detail>,
    /// The hidden categories.
    pub hidden: Option<Vec<Category>>,
    /// The category overrides.
    pub overrides: Option<Vec<(Category, Override)>>,
    /// The filters with their overrides.
    pub filters: Option<Vec<(ObjectId, Override)>>,
    /// The named settings, as stored: the display of 3D views ([`crate::view_look`]).
    pub settings: Option<Value>,
}

impl Template {
    /// The style and the look of 3D views, when the template sets them.
    #[must_use]
    pub fn display(&self) -> Option<(VisualStyle, Look)> {
        let values = [self.settings.clone()];
        let get = |key: &str| view_settings::get(&values, 0, key);
        let style = get(view_look::STYLE)?;
        let style = VisualStyle::ALL.into_iter().find(|s| s.name() == style)?;
        Some((style, Look::read_as(style, get)))
    }

    /// Makes the template set the style and the look of 3D views, or stop setting them.
    pub fn set_display(&mut self, display: Option<(VisualStyle, Look)>) {
        let mut set = |key: &str, value: Option<&str>| {
            self.settings = view_settings::with(&[self.settings.take()], 0, key, value);
        };
        for key in view_look::KEYS {
            set(key, None);
        }
        if let Some((style, look)) = display {
            set(view_look::STYLE, Some(style.name()));
            for (key, value) in look.settings() {
                set(key, Some(&value));
            }
        }
    }

    /// The template of a record.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Self {
        use template_field as f;
        let set = |at: usize| matches!(values.get(at), Some(Some(_)));
        Self {
            name: types::text(values, f::NAME).unwrap_or_default().to_owned(),
            scale: match values.get(f::SCALE) {
                Some(Some(Value::F64(s))) if s.is_finite() && *s > 0.0 => Some(*s),
                _ => None,
            },
            detail: set(f::DETAIL).then(|| Detail::of_field(values, f::DETAIL)),
            hidden: set(f::HIDDEN)
                .then(|| categories_of(types::text(values, f::HIDDEN).unwrap_or_default())),
            overrides: set(f::OVERRIDES).then(|| read_categories(values, f::OVERRIDES)),
            filters: set(f::FILTERS).then(|| read_filters(values, f::FILTERS)),
            settings: values.get(f::SETTINGS).cloned().flatten(),
        }
    }

    /// The record's values, in field order.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        vec![
            Some(Value::String(self.name.clone())),
            self.scale.map(Value::F64),
            self.detail.map(|d| Value::Enum(d.code())),
            self.hidden
                .as_deref()
                .map(|h| Value::String(categories_text(h))),
            self.overrides.as_deref().map(categories_value),
            self.filters.as_deref().map(filters_value),
            self.settings.clone(),
        ]
    }
}

/// Where a view record keeps its template, overrides and filters.
#[must_use]
pub fn slots(view_key: &str) -> Option<[usize; 3]> {
    use types::{model_view as m, plan_view as p};
    match view_key {
        types::PLAN_VIEW => Some([p::TEMPLATE, p::OVERRIDES, p::FILTERS]),
        types::MODEL_VIEW => Some([m::TEMPLATE, m::OVERRIDES, m::FILTERS]),
        _ => None,
    }
}

/// The setting of a view that names the template it tries, in place of its own.
pub const TRIED: &str = "temp.template";

/// The template the view record with `values` of type `view_key` tries for the moment.
#[must_use]
pub fn tried(snapshot: &Snapshot, view_key: &str, values: &[Option<Value>]) -> Option<ObjectId> {
    let text = view_settings::get(values, view_settings::slot(view_key)?, TRIED)?;
    let id = spatial::objects(snapshot, VIEW_TEMPLATE)
        .iter()
        .find(|t| t.id.to_string() == text)?
        .id;
    Some(id)
}

/// The template the view record with `values` of type `view_key` is drawn with: the one it tries,
/// else the one it is bound to.
#[must_use]
pub fn template_of(
    snapshot: &Snapshot,
    view_key: &str,
    values: &[Option<Value>],
) -> Option<Template> {
    let [template, ..] = slots(view_key)?;
    let bound = || match values.get(template) {
        Some(Some(Value::Reference(id))) => Some(*id),
        _ => None,
    };
    let id = tried(snapshot, view_key, values).or_else(bound)?;
    (spatial::type_of(snapshot, id).as_deref() == Some(VIEW_TEMPLATE))
        .then(|| spatial::get(snapshot, id))
        .flatten()
        .map(|t| Template::from_values(&t.values))
}

/// What a view draws with: its own overrides and filters, or its template's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Graphics {
    /// The category overrides.
    pub categories: Vec<(Category, Override)>,
    /// The filters with their overrides, the strongest first.
    pub filters: Vec<(ObjectId, Override)>,
}

/// The graphics of the view record `view`.
#[must_use]
pub fn of_view(snapshot: &Snapshot, view: &Object) -> Graphics {
    let key = spatial::type_of(snapshot, view.id).unwrap_or_default();
    let Some([_, overrides, filters]) = slots(&key) else {
        return Graphics::default();
    };
    let template = template_of(snapshot, &key, &view.values).unwrap_or_default();
    Graphics {
        categories: template
            .overrides
            .unwrap_or_else(|| read_categories(&view.values, overrides)),
        filters: template
            .filters
            .unwrap_or_else(|| read_filters(&view.values, filters)),
    }
}

/// The object style of every category that has one.
#[must_use]
pub fn object_styles(snapshot: &Snapshot) -> BTreeMap<Category, Override> {
    spatial::objects(snapshot, OBJECT_STYLE)
        .iter()
        .filter_map(|o| {
            let category = category_of(types::text(&o.values, style_field::CATEGORY)?)?;
            let style = Override {
                color: types::text(&o.values, style_field::COLOR).map(str::to_owned),
                weight: match o.values.get(style_field::WEIGHT) {
                    Some(Some(Value::F64(w))) if w.is_finite() => Some(*w),
                    _ => None,
                },
                ..Override::default()
            };
            Some((category, style))
        })
        .collect()
}

/// Every record the graphics of a view may read besides the view: templates, filters, object
/// styles, selection sets and what a filter rule reads.
#[must_use]
pub fn dependencies(snapshot: &Snapshot) -> Vec<Arc<Object>> {
    let mut out = Vec::new();
    for key in [
        VIEW_TEMPLATE,
        VIEW_FILTER,
        OBJECT_STYLE,
        types::SELECTION_SET,
    ] {
        out.extend(spatial::objects(snapshot, key));
    }
    // Parameters and variables only matter to the rules of filters.
    if !spatial::objects(snapshot, VIEW_FILTER).is_empty() {
        out.extend(spatial::objects(snapshot, types::PARAMETER));
        out.extend(spatial::objects(snapshot, types::VARIABLE));
    }
    out
}

/// The values a filter rule reads of one element: its name (`name`), its type's name (`type`),
/// its fields and its type's fields by their field names, and its parameters by identifier.
struct Elements<'a> {
    snapshot: &'a Snapshot,
    variables: Vec<(variable::Variable, Evaluated)>,
}

impl<'a> Elements<'a> {
    fn new(snapshot: &'a Snapshot) -> Self {
        Self {
            snapshot,
            // A broken variable leaves the rules that read one unmatched.
            variables: variable::evaluate(snapshot).unwrap_or_default(),
        }
    }

    fn fields(&self, object: &Object, into: &mut BTreeMap<String, SolveValue>) {
        let Some(key) = spatial::type_of(self.snapshot, object.id) else {
            return;
        };
        let Some(decl) = self.snapshot.registry().get(&key) else {
            return;
        };
        for (field, value) in decl.schema.fields.iter().zip(&object.values) {
            let value = match value {
                Some(Value::String(s)) => SolveValue::text(s.as_str()),
                Some(Value::Bool(b)) => SolveValue::Bool(*b),
                Some(Value::F64(v)) => Evaluated::Number(*v).to_solve(DataType::Number),
                Some(Value::I64(v)) => {
                    #[allow(clippy::cast_precision_loss, reason = "small counts")]
                    let v = *v as f64;
                    Evaluated::Number(v).to_solve(DataType::Number)
                }
                Some(Value::Quantity(q)) => SolveValue::Number(*q),
                Some(Value::Enum(code)) => match &field.value_type {
                    arc_doc::ValueType::Enum(variants) => {
                        match variants.iter().find(|v| v.code == *code) {
                            Some(v) => SolveValue::text(v.name.as_str()),
                            None => continue,
                        }
                    }
                    _ => continue,
                },
                _ => continue,
            };
            into.insert(field.name.clone(), value);
        }
    }

    fn of(&self, object: &Object) -> BTreeMap<String, SolveValue> {
        let mut out = BTreeMap::new();
        if let Some((_, t)) = element_type::type_of_object(self.snapshot, object) {
            self.fields(&t, &mut out);
            out.insert("type".to_owned(), SolveValue::text(element_type::name(&t)));
        }
        self.fields(object, &mut out);
        if let Ok(rows) = parameter::evaluate(self.snapshot, object, &self.variables) {
            for r in rows {
                out.insert(
                    r.parameter.identifier.clone(),
                    r.value.to_solve(r.parameter.data),
                );
            }
        }
        out
    }
}

/// What says which elements a filter takes.
enum Rule {
    Formula(Box<Formula>),
    Conditions(Conditions),
}

impl Rule {
    fn of(values: &[Option<Value>]) -> Option<Self> {
        if let Some(text) = types::text(values, filter_field::CONDITIONS) {
            return Conditions::read(text).map(Self::Conditions);
        }
        let rule = types::text(values, filter_field::RULE)?;
        Some(Self::Formula(Box::new(Formula::new(rule, None).ok()?)))
    }

    fn takes(&self, values: &BTreeMap<String, SolveValue>) -> bool {
        match self {
            Self::Formula(rule) => {
                let names = |name: &str| Ok(values.get(name).cloned());
                matches!(
                    rule.evaluate(&names, DataType::Boolean),
                    Ok(Evaluated::Bool(true))
                )
            }
            Self::Conditions(rows) => rows.hold(values),
        }
    }
}

/// The filters of `graphics` with their records read.
fn rules(snapshot: &Snapshot, graphics: &Graphics) -> Vec<(Vec<Category>, Rule, Override)> {
    graphics
        .filters
        .iter()
        .filter_map(|(id, o)| {
            if spatial::type_of(snapshot, *id).as_deref() != Some(VIEW_FILTER) {
                return None;
            }
            let filter = spatial::get(snapshot, *id)?;
            let categories = categories_of(
                types::text(&filter.values, filter_field::CATEGORIES).unwrap_or_default(),
            );
            Some((categories, Rule::of(&filter.values)?, o.clone()))
        })
        .collect()
}

/// The elements the view filter `filter` takes; `None` when it is no filter or its rule cannot be
/// read.
#[must_use]
pub fn taken(snapshot: &Snapshot, filter: &Object) -> Option<BTreeSet<ObjectId>> {
    let named = types::text(&filter.values, filter_field::CATEGORIES)?;
    let categories = categories_of(named);
    let rule = Rule::of(&filter.values)?;
    let elements = Elements::new(snapshot);
    let mut out = BTreeSet::new();
    for key in types::ELEMENTS {
        for object in spatial::objects(snapshot, key) {
            if Category::of_element(key, &object.values).is_some_and(|c| categories.contains(&c))
                && rule.takes(&elements.of(&object))
            {
                out.insert(object.id);
            }
        }
    }
    Some(out)
}

/// The rule of the records of this module: a filter has a category and a rule that parses, an
/// object style names a category, and a color is `#rrggbb`.
pub(crate) fn problem(key: &str, object: &Object) -> Option<arc_base::Error> {
    let v = &object.values;
    let bad = match key {
        VIEW_FILTER => {
            let named = types::text(v, filter_field::CATEGORIES).map(categories_of);
            let rule = types::text(v, filter_field::RULE);
            named.is_none_or(|c| c.is_empty())
                || rule.is_none_or(|r| Formula::new(r, None).is_err())
                || types::text(v, filter_field::CONDITIONS)
                    .is_some_and(|t| Conditions::read(t).is_none())
        }
        OBJECT_STYLE => {
            types::text(v, style_field::CATEGORY)
                .and_then(category_of)
                .is_none()
                || types::text(v, style_field::COLOR).is_some_and(|c| parse_color(c).is_none())
        }
        _ => false,
    };
    bad.then(|| {
        arc_base::Error::new(crate::error::codes::GRAPHICS_INVALID)
            .with_arg("name", types::text(v, 0).unwrap_or_default().to_owned())
    })
}

/// Whether the view record `view` takes the field `field` from its template, so that setting it
/// on the view would change nothing.
#[must_use]
pub fn controls(snapshot: &Snapshot, view: &Object, field: &str) -> bool {
    let Some(key) = spatial::type_of(snapshot, view.id) else {
        return false;
    };
    let Some(template) = template_of(snapshot, &key, &view.values) else {
        return false;
    };
    match field {
        "scale" => template.scale.is_some(),
        "detail" => template.detail.is_some(),
        "overrides" => template.overrides.is_some(),
        "filters" => template.filters.is_some(),
        "style" => template.display().is_some(),
        f if view_look::KEYS.contains(&f) => template.display().is_some(),
        f => template.hidden.is_some() && Category::ALL.iter().any(|c| c.field() == f),
    }
}

/// The graphics a plan view gives single elements.
#[must_use]
pub fn read_elements(values: &[Option<Value>]) -> Vec<(ObjectId, Override)> {
    entries(values, types::plan_view::ELEMENT_OVERRIDES)
        .filter_map(|record| match record.first() {
            Some(Some(Value::Reference(id))) => Some((*id, Override::read(record.get(1..)?))),
            _ => None,
        })
        .collect()
}

/// The stored value of [`read_elements`].
#[must_use]
pub fn elements_value(list: &[(ObjectId, Override)]) -> Value {
    Value::List(
        list.iter()
            .map(|(id, o)| {
                let mut record = vec![Some(Value::Reference(*id))];
                record.extend(o.values());
                Value::Record(record)
            })
            .collect(),
    )
}

/// Lays the graphics of the view record `view` over `overrides`, which already holds what the
/// view hides; without a view, the object styles alone. `ids` lists the elements drawn; it is
/// asked only when the view has filters.
pub fn apply(
    snapshot: &Snapshot,
    view: Option<&Object>,
    ids: impl FnOnce() -> Vec<ObjectId>,
    overrides: &mut Overrides,
) {
    let graphics = view.map(|v| of_view(snapshot, v)).unwrap_or_default();
    let styles = object_styles(snapshot);
    for category in Category::ALL {
        let own = graphics
            .categories
            .iter()
            .find(|(c, _)| *c == category)
            .map(|(_, o)| o.graphic())
            .unwrap_or_default();
        let style = styles
            .get(&category)
            .map(Override::graphic)
            .unwrap_or_default();
        let mut both = own.or(&style);
        let line = view.map_or(LineType::Usual, |v| LineType::of(snapshot, v, category));
        if line != LineType::Usual {
            both.linetype = Some(Some(line.id()));
        }
        if both == GraphicOverride::default() {
            continue;
        }
        let entry = overrides
            .by_category
            .entry(category.key().to_owned())
            .or_default();
        *entry = entry.or(&both);
    }
    // A single element's graphics come before those of its category and filters.
    let single = view
        .filter(|v| spatial::type_of(snapshot, v.id).as_deref() == Some(types::PLAN_VIEW))
        .map(|v| read_elements(&v.values))
        .unwrap_or_default();
    for (id, o) in &single {
        let entry = overrides.by_object.entry(*id).or_default();
        *entry = entry.or(&o.graphic());
    }
    let rules = rules(snapshot, &graphics);
    let set = view.and_then(|v| crate::selection::of_view(snapshot, v.id));
    if rules.is_empty() && set.is_none() {
        return;
    }
    let ids = ids();
    if let Some((_, members)) = &set {
        for id in &ids {
            if !crate::selection::holds(snapshot, members, *id) {
                overrides.by_object.entry(*id).or_default().visible = Some(false);
            }
        }
    }
    if rules.is_empty() {
        return;
    }
    let elements = Elements::new(snapshot);
    for id in ids {
        let Some(object) = spatial::get(snapshot, id) else {
            continue;
        };
        let Some(category) = spatial::type_of(snapshot, id)
            .as_deref()
            .and_then(Category::of_key)
        else {
            continue;
        };
        let mut matched = GraphicOverride::default();
        let mut values = None;
        for (categories, rule, o) in &rules {
            if !categories.contains(&category) {
                continue;
            }
            let values = values.get_or_insert_with(|| elements.of(&object));
            if rule.takes(values) {
                matched = matched.or(&o.graphic());
            }
        }
        if matched == GraphicOverride::default() {
            continue;
        }
        // What the view hides stays hidden.
        if overrides
            .by_category
            .get(category.key())
            .is_some_and(|c| c.visible == Some(false))
        {
            matched.visible = None;
        }
        let entry = overrides.by_object.entry(id).or_default();
        *entry = entry.or(&matched);
    }
}
