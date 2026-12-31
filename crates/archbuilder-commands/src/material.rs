//! The commands of materials: `archbuilder.material.create`, `set`, `duplicate`, `delete`,
//! `add_from_library`, `create_missing` (a material for every layer material that has none, its
//! graphics guessed from the name) and `list` (read-only). A layer refers to a material by name,
//! so renaming a material also renames it in every type that uses it, and a material that is used
//! is deleted only with another to take its place. Each change is one transaction.

use arc_base::{Color, Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::element_type::Layers;
use archbuilder_model::material::{
    self, Class, EXTRA_NUMBERS, EXTRA_TEXTS, Library, Material, Pattern,
};
use archbuilder_model::materials;
use archbuilder_model::names;
use archbuilder_model::spatial;
use archbuilder_model::texture::{self, Texture};
use archbuilder_model::types::{self, MATERIAL};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json, json};

use crate::error::codes;
use crate::structure::{create, ensure_valid, expect};

/// A message of the catalog, named by identifier.
struct MessageId {
    message_id: &'static str,
}

/// The identifier of the create-material command.
pub const MATERIAL_CREATE: &str = "archbuilder.material.create";
/// The identifier of the set-material command.
pub const MATERIAL_SET: &str = "archbuilder.material.set";
/// The identifier of the delete-material command.
pub const MATERIAL_DELETE: &str = "archbuilder.material.delete";
/// The identifier of the command that makes the materials that layers name.
pub const MATERIAL_CREATE_MISSING: &str = "archbuilder.material.create_missing";
/// The identifier of the command that copies a material.
pub const MATERIAL_DUPLICATE: &str = "archbuilder.material.duplicate";
/// The identifier of the command that takes materials of the library into the project.
pub const MATERIAL_ADD_FROM_LIBRARY: &str = "archbuilder.material.add_from_library";
/// The most library materials taken at once.
const MAX_ADDED: usize = 500;
/// The identifier of the list-materials command.
pub const MATERIAL_LIST: &str = "archbuilder.material.list";

/// Declares the parameters of a command that takes material values: its own fields, then the
/// values, each absent one keeping what the material has. (A flattened struct would accept
/// misspelled names silently.)
macro_rules! with_values {
    ($(#[$meta:meta])* $name:ident { $($(#[$own_meta:meta])* $own:ident: $own_type:ty,)* }) => {
        $(#[$meta])*
        #[derive(Debug, Default, Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            $($(#[$own_meta])* pub $own: $own_type,)*
            /// The class: generic, concrete, masonry, metal, wood, insulation, gypsum, glass, earth,
            /// finish, ceiling, ceramic, textile, flooring, gas, liquid, misc, paint, plaster,
            /// plastic, stone, tile or membrane. Its usual graphics and physical values are the start
            /// of a new material.
            #[serde(default)]
            pub class: Option<String>,
            /// The shading color, `#rrggbb`.
            #[serde(default)]
            pub color: Option<String>,
            /// The transparency of the shading, 0 to 1.
            #[serde(default)]
            pub transparency: Option<f64>,
            /// The cut pattern: none, solid, concrete, brick, insulation_soft, insulation_rigid, wood,
            /// earth, gravel, gypsum, steel, tile or sand.
            #[serde(default)]
            pub cut_pattern: Option<String>,
            /// The color of the cut pattern, `#rrggbb`; empty text takes the drawing's gray again.
            #[serde(default)]
            pub cut_color: Option<String>,
            /// The surface roughness, 0 to 1.
            #[serde(default)]
            pub roughness: Option<f64>,
            /// The density in kg per cubic meter; 0 is unknown.
            #[serde(default)]
            pub density: Option<f64>,
            /// The thermal conductivity in W per meter and kelvin; 0 is unknown.
            #[serde(default)]
            pub conductivity: Option<f64>,
            /// The specific heat capacity in J per kg and kelvin; 0 is unknown.
            #[serde(default)]
            pub heat_capacity: Option<f64>,
            /// The embodied carbon in kg of CO2 equivalent per kg.
            #[serde(default)]
            pub carbon_factor: Option<f64>,
            /// The cost of one cubic meter; 0 is unknown.
            #[serde(default)]
            pub unit_cost: Option<f64>,
            /// A description.
            #[serde(default)]
            #[schemars(length(max = 512))]
            pub description: Option<String>,
            /// The keynote key.
            #[serde(default)]
            #[schemars(length(max = 64))]
            pub keynote: Option<String>,
            /// What covers its faces in 3D: none, brick, block, tile, planks, parquet, stone, concrete,
            /// plaster, roof_tile, seam, gravel, grass or picture.
            #[serde(default)]
            pub texture: Option<String>,
            /// The width of one repeat of the texture in meters; 0 is its usual width.
            #[serde(default)]
            pub texture_size: Option<f64>,
            /// The turn of the texture in degrees counterclockwise.
            #[serde(default)]
            pub texture_angle: Option<f64>,
            /// How many times more it holds vapor back than still air; 0 takes the usual value of
            /// its class and name.
            #[serde(default)]
            pub vapor_resistance: Option<f64>,
            /// The color of shaded views, `#rrggbb`; empty text takes the color of the appearance.
            #[serde(default)]
            pub shading_color: Option<String>,
            /// The pattern on the faces that are seen, named like a cut pattern.
            #[serde(default)]
            pub surface_pattern: Option<String>,
            /// The color of the surface pattern, `#rrggbb`; empty text takes none.
            #[serde(default)]
            pub surface_color: Option<String>,
            /// Whether it shines as a metal.
            #[serde(default)]
            pub metallic: Option<bool>,
            /// The strength of the relief, 0 to 1.
            #[serde(default)]
            pub bump: Option<f64>,
            /// The light it gives off, cd per square meter.
            #[serde(default)]
            pub emission: Option<f64>,
            /// The thermal emissivity, 0 to 1.
            #[serde(default)]
            pub emissivity: Option<f64>,
            /// The porosity, 0 to 1.
            #[serde(default)]
            pub porosity: Option<f64>,
            /// The elastic modulus in MPa.
            #[serde(default)]
            pub elastic_modulus: Option<f64>,
            /// The characteristic strength in MPa.
            #[serde(default)]
            pub strength: Option<f64>,
            /// The thermal expansion in millionths per kelvin.
            #[serde(default)]
            pub thermal_expansion: Option<f64>,
            /// Who makes it.
            #[serde(default)]
            #[schemars(length(max = 256))]
            pub manufacturer: Option<String>,
            /// The model of the product.
            #[serde(default)]
            #[schemars(length(max = 256))]
            pub product_model: Option<String>,
            /// A web address.
            #[serde(default)]
            #[schemars(length(max = 512))]
            pub url: Option<String>,
            /// The mark in drawings and schedules.
            #[serde(default)]
            #[schemars(length(max = 64))]
            pub mark: Option<String>,
            /// Comments.
            #[serde(default)]
            #[schemars(length(max = 2048))]
            pub comments: Option<String>,
            /// Words it is found by.
            #[serde(default)]
            #[schemars(length(max = 512))]
            pub keywords: Option<String>,
            /// Where its values come from.
            #[serde(default)]
            #[schemars(length(max = 256))]
            pub source: Option<String>,
            /// The key of the library material it was copied from.
            #[serde(default)]
            #[schemars(length(max = 64))]
            pub library_key: Option<String>,
        }

        impl $name {
            fn values(&self) -> Values<'_> {
                Values {
                    class: self.class.as_deref(),
                    color: self.color.as_deref(),
                    transparency: self.transparency,
                    cut_pattern: self.cut_pattern.as_deref(),
                    cut_color: self.cut_color.as_deref(),
                    roughness: self.roughness,
                    density: self.density,
                    conductivity: self.conductivity,
                    heat_capacity: self.heat_capacity,
                    carbon_factor: self.carbon_factor,
                    unit_cost: self.unit_cost,
                    description: self.description.as_deref(),
                    keynote: self.keynote.as_deref(),
                    texture: self.texture.as_deref(),
                    texture_size: self.texture_size,
                    texture_angle: self.texture_angle,
                    vapor_resistance: self.vapor_resistance,
                    shading_color: self.shading_color.as_deref(),
                    surface_pattern: self.surface_pattern.as_deref(),
                    surface_color: self.surface_color.as_deref(),
                    metallic: self.metallic,
                    // In the order of `EXTRA_NUMBERS`.
                    numbers: [
                        self.bump,
                        self.emission,
                        self.emissivity,
                        self.porosity,
                        self.elastic_modulus,
                        self.strength,
                        self.thermal_expansion,
                    ],
                    // In the order of `EXTRA_TEXTS`.
                    texts: [
                        self.manufacturer.as_deref(),
                        self.product_model.as_deref(),
                        self.url.as_deref(),
                        self.mark.as_deref(),
                        self.comments.as_deref(),
                        self.keywords.as_deref(),
                        self.source.as_deref(),
                        self.library_key.as_deref(),
                    ],
                }
            }
        }
    };
}

/// The values a command was given.
struct Values<'a> {
    class: Option<&'a str>,
    color: Option<&'a str>,
    transparency: Option<f64>,
    cut_pattern: Option<&'a str>,
    cut_color: Option<&'a str>,
    roughness: Option<f64>,
    density: Option<f64>,
    conductivity: Option<f64>,
    heat_capacity: Option<f64>,
    carbon_factor: Option<f64>,
    unit_cost: Option<f64>,
    description: Option<&'a str>,
    keynote: Option<&'a str>,
    texture: Option<&'a str>,
    texture_size: Option<f64>,
    texture_angle: Option<f64>,
    vapor_resistance: Option<f64>,
    shading_color: Option<&'a str>,
    surface_pattern: Option<&'a str>,
    surface_color: Option<&'a str>,
    metallic: Option<bool>,
    numbers: [Option<f64>; EXTRA_NUMBERS.len()],
    texts: [Option<&'a str>; EXTRA_TEXTS.len()],
}

with_values!(
    /// Parameters of `archbuilder.material.create`.
    CreateMaterial {
        /// The name; layers of this name take the material's graphics.
        #[schemars(length(min = 1, max = 256))]
        name: String,
    }
);

with_values!(
    /// Parameters of `archbuilder.material.set`.
    SetMaterial {
        /// The material: its identifier or its name.
        #[schemars(length(min = 1, max = 256))]
        material: String,
        /// A new name, written into every type that uses the material.
        #[serde(default)]
        #[schemars(length(min = 1, max = 256))]
        name: Option<String>,
    }
);

/// Parameters of `archbuilder.material.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteMaterial {
    /// The material: its identifier or its name.
    #[schemars(length(min = 1, max = 256))]
    pub material: String,
    /// The material that takes its place where it is used; needed when it is used.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub replacement: Option<String>,
}

/// Parameters of `archbuilder.material.duplicate`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DuplicateMaterial {
    /// The material: its identifier or its name.
    #[schemars(length(min = 1, max = 256))]
    pub material: String,
    /// The name of the copy; absent is a free one after the material.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
}

/// Parameters of `archbuilder.material.add_from_library`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddFromLibrary {
    /// The keys of the library materials.
    pub keys: Vec<String>,
    /// The language of the names: `en` (default) or `tr`.
    #[serde(default)]
    pub language: String,
}

/// The materials of the project that stand for the library materials asked for.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MaterialsAdded {
    /// The materials, in the order of the keys.
    pub materials: Vec<IdParam>,
    /// How many of them were made now.
    pub created: usize,
}

/// Parameters of the material commands that take none.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoParams {}

/// A material that a command made or changed.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MaterialMade {
    /// The material.
    pub material: IdParam,
}

/// What `archbuilder.material.create_missing` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MaterialsMade {
    /// How many materials were made.
    pub created: usize,
}

/// One material of `archbuilder.material.list`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MaterialRow {
    /// The identifier.
    pub id: String,
    /// The name.
    pub name: String,
    /// The class.
    pub class: String,
    /// The shading color, `#rrggbb`.
    pub color: String,
    /// The transparency.
    pub transparency: f64,
    /// The cut pattern.
    pub cut_pattern: String,
    /// The density.
    pub density: f64,
    /// The thermal conductivity.
    pub conductivity: f64,
    /// The carbon factor.
    pub carbon_factor: f64,
    /// The cost of a cubic meter.
    pub unit_cost: f64,
    /// The keynote key.
    pub keynote: String,
    /// What covers its faces in 3D.
    pub texture: String,
    /// Whether a layer of a type uses it.
    pub used: bool,
}

/// The linear color of `#rrggbb`.
pub(crate) fn parse_color(text: &str) -> Result<Color> {
    let bad = || Error::new(codes::MATERIAL_COLOR).with_arg("color", text);
    let hex = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let channel = |at: usize| -> Result<f32> {
        let byte = hex
            .get(at..at + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .ok_or_else(bad)?;
        let s = f32::from(byte) / 255.0;
        Ok(if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        })
    };
    Ok(Color::new(channel(0)?, channel(2)?, channel(4)?, 1.0))
}

/// `#rrggbb` of a linear color.
#[must_use]
pub fn color_text(color: Color) -> String {
    let byte = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let s = if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        // In 0..=255 by the clamp above.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a rounded value in 0..=255"
        )]
        let out = (s * 255.0).round() as u8;
        out
    };
    format!(
        "#{:02x}{:02x}{:02x}",
        byte(color.r),
        byte(color.g),
        byte(color.b)
    )
}

fn class_of(name: &str) -> Result<Class> {
    Class::ALL
        .into_iter()
        .find(|c| c.name() == name)
        .ok_or_else(|| Error::new(codes::MATERIAL_VALUE).with_arg("field", "class"))
}

/// Writes the given values over `out`.
#[allow(clippy::too_many_lines, reason = "one step per field")]
fn apply(out: &mut Material, v: &Values<'_>) -> Result<()> {
    let number = |field: &str, range: (f64, f64), given: Option<f64>, at: &mut f64| {
        let Some(x) = given else { return Ok(()) };
        if !(x.is_finite() && x >= range.0 && x <= range.1) {
            return Err(Error::new(codes::MATERIAL_VALUE).with_arg("field", field));
        }
        *at = x;
        Ok(())
    };
    if let Some(class) = v.class {
        out.class = class_of(class)?;
    }
    if let Some(color) = v.color {
        out.color = parse_color(color)?;
    }
    if let Some(pattern) = v.cut_pattern {
        out.cut_pattern = Pattern::ALL
            .into_iter()
            .find(|p| p.name() == pattern)
            .ok_or_else(|| Error::new(codes::MATERIAL_VALUE).with_arg("field", "cut_pattern"))?;
    }
    for (given, color) in [
        (v.cut_color, &mut out.cut_color),
        (v.shading_color, &mut out.extra.shading_color),
        (v.surface_color, &mut out.extra.surface_color),
    ] {
        if let Some(text) = given {
            *color = match text.trim() {
                "" => None,
                c => Some(parse_color(c)?),
            };
        }
    }
    if let Some(pattern) = v.surface_pattern {
        out.extra.surface_pattern = Pattern::ALL
            .into_iter()
            .find(|p| p.name() == pattern)
            .ok_or_else(|| {
                Error::new(codes::MATERIAL_VALUE).with_arg("field", "surface_pattern")
            })?;
    }
    if let Some(metallic) = v.metallic {
        out.extra.metallic = metallic;
    }
    for ((name, range, at), given) in EXTRA_NUMBERS.into_iter().zip(v.numbers) {
        number(name, range, given, at(&mut out.extra))?;
    }
    for ((name, most, at), given) in EXTRA_TEXTS.into_iter().zip(v.texts) {
        if let Some(text) = given {
            if text.len() as u64 > most {
                return Err(Error::new(codes::MATERIAL_VALUE).with_arg("field", name));
            }
            text.trim().clone_into(at(&mut out.extra));
        }
    }
    number(
        "transparency",
        material::UNIT_RANGE,
        v.transparency,
        &mut out.transparency,
    )?;
    number(
        "roughness",
        material::UNIT_RANGE,
        v.roughness,
        &mut out.roughness,
    )?;
    number(
        "density",
        material::DENSITY_RANGE,
        v.density,
        &mut out.density,
    )?;
    number(
        "conductivity",
        material::CONDUCTIVITY_RANGE,
        v.conductivity,
        &mut out.conductivity,
    )?;
    number(
        "heat_capacity",
        material::HEAT_CAPACITY_RANGE,
        v.heat_capacity,
        &mut out.heat_capacity,
    )?;
    number(
        "carbon_factor",
        material::CARBON_RANGE,
        v.carbon_factor,
        &mut out.carbon_factor,
    )?;
    number(
        "unit_cost",
        material::COST_RANGE,
        v.unit_cost,
        &mut out.unit_cost,
    )?;
    if let Some(text) = v.description {
        out.description = text.trim().to_owned();
    }
    if let Some(text) = v.keynote {
        out.keynote = text.trim().to_owned();
    }
    if let Some(name) = v.texture {
        out.texture = Texture::ALL
            .into_iter()
            .find(|t| t.name() == name)
            .ok_or_else(|| Error::new(codes::MATERIAL_VALUE).with_arg("field", "texture"))?;
    }
    number(
        "texture_size",
        texture::SIZE_RANGE,
        v.texture_size,
        &mut out.texture_size,
    )?;
    let mut degrees = out.texture_angle.to_degrees();
    number(
        "texture_angle",
        (-360.0, 360.0),
        v.texture_angle,
        &mut degrees,
    )?;
    if v.texture_angle.is_some() {
        out.texture_angle = degrees.to_radians();
    }
    number(
        "vapor_resistance",
        material::VAPOR_RANGE,
        v.vapor_resistance,
        &mut out.vapor_resistance,
    )?;
    Ok(())
}

/// The material named by an identifier or a name.
///
/// # Errors
/// The error of a wrong kind when there is none.
pub fn find(snapshot: &Snapshot, text: &str) -> Result<ObjectId> {
    spatial::objects(snapshot, MATERIAL)
        .iter()
        .find(|o| {
            o.id.to_string() == text.trim()
                || types::text(&o.values, 0).is_some_and(|n| names::same(n, text))
        })
        .map(|o| o.id)
        .ok_or_else(|| Error::new(codes::KIND_MISMATCH).with_arg("expected", MATERIAL))
}

/// Makes the record of `material` in the project.
///
/// # Errors
/// The errors of the transaction.
pub fn add(ctx: &mut Context<'_>, material: &Material) -> Result<ObjectId> {
    let owner = crate::element_type::project(ctx.snapshot())?;
    let id = create(ctx, MATERIAL, Some(owner), material.values())?;
    for (field, value) in material.late_values() {
        if value.is_some() {
            ctx.txn()?.modify(id, FieldPath::new(field), value)?;
        }
    }
    Ok(id)
}

/// Writes `new` over the material `id`, but for its picture and its uses; only what differs.
///
/// # Errors
/// The errors of the transaction.
pub fn write(ctx: &mut Context<'_>, id: ObjectId, new: &Material) -> Result<()> {
    let object = expect(ctx.snapshot(), id, MATERIAL)?;
    let names: Vec<String> = ctx
        .snapshot()
        .registry()
        .get(MATERIAL)
        .map(|d| d.schema.fields.iter().map(|f| f.name.to_string()).collect())
        .unwrap_or_default();
    let early = new.values().into_iter().zip(&names);
    let early = early.map(|(value, name)| (name.as_str(), value));
    for (field, value) in early.chain(new.late_values()) {
        let before = names
            .iter()
            .position(|n| n == field)
            .and_then(|at| object.values.get(at).cloned().flatten());
        if before != value {
            ctx.txn()?.modify(id, FieldPath::new(field), value)?;
        }
    }
    Ok(())
}

/// The material that `p` describes: the usual values of its class, or of its name, with the
/// given ones over them.
///
/// # Errors
/// `ab.cmd.material_value` or the color error for a value out of range.
pub fn material_from(p: &CreateMaterial) -> Result<Material> {
    let mut material = match &p.class {
        Some(class) => Material::of_class(&p.name, class_of(class)?),
        None => Material::guess(&p.name),
    };
    apply(&mut material, &p.values())?;
    Ok(material)
}

/// The values of `m` as the parameters of `archbuilder.material.create`, all of them.
#[must_use]
pub fn params_of(m: &Material) -> Map<String, Json> {
    let color = |c: Option<Color>| c.map(color_text).unwrap_or_default();
    let mut extra = m.extra.clone();
    let Json::Object(mut out) = json!({
        "name": m.name, "class": m.class.name(), "color": color_text(m.color),
        "transparency": m.transparency, "cut_pattern": m.cut_pattern.name(),
        "cut_color": color(m.cut_color), "roughness": m.roughness, "density": m.density,
        "conductivity": m.conductivity, "heat_capacity": m.heat_capacity,
        "carbon_factor": m.carbon_factor, "unit_cost": m.unit_cost,
        "description": m.description, "keynote": m.keynote, "texture": m.texture.name(),
        "texture_size": m.texture_size, "texture_angle": m.texture_angle.to_degrees(),
        "vapor_resistance": m.vapor_resistance,
        "shading_color": color(extra.shading_color),
        "surface_pattern": extra.surface_pattern.name(),
        "surface_color": color(extra.surface_color), "metallic": extra.metallic,
    }) else {
        return Map::new();
    };
    for (name, _, at) in EXTRA_TEXTS {
        out.insert(name.to_owned(), json!(at(&mut extra)));
    }
    for (name, _, at) in EXTRA_NUMBERS {
        out.insert(name.to_owned(), json!(*at(&mut extra)));
    }
    out
}

fn make(ctx: &mut Context<'_>, p: CreateMaterial) -> Result<MaterialMade> {
    let material = material_from(&p)?;
    let id = add(ctx, &material)?;
    ensure_valid(ctx)?;
    Ok(MaterialMade {
        material: IdParam(id),
    })
}

fn duplicate(ctx: &mut Context<'_>, p: DuplicateMaterial) -> Result<MaterialMade> {
    let id = find(ctx.snapshot(), &p.material)?;
    let object = expect(ctx.snapshot(), id, MATERIAL)?;
    let taken: Vec<String> = Library::of(ctx.snapshot())
        .iter()
        .map(|(_, m)| m.name.clone())
        .collect();
    let wanted = p.name.as_deref().map(str::trim);
    let name = match wanted {
        Some(name) if !taken.iter().any(|t| names::same(t, name)) => name.to_owned(),
        _ => crate::transfer::free_name(&taken, wanted.unwrap_or(&Material::of(&object).name)),
    };
    let mut values = object.values.clone();
    if let Some(first) = values.first_mut() {
        *first = Some(Value::String(name));
    }
    // The copy is a material of its own, not the one of the library.
    if let Some(key) = values.get_mut(material::field::TEXTS + EXTRA_TEXTS.len() - 1) {
        *key = None;
    }
    let owner = crate::element_type::project(ctx.snapshot())?;
    let id = create(ctx, MATERIAL, Some(owner), values)?;
    ensure_valid(ctx)?;
    Ok(MaterialMade {
        material: IdParam(id),
    })
}

pub(crate) fn add_from_library(ctx: &mut Context<'_>, p: AddFromLibrary) -> Result<MaterialsAdded> {
    let unknown = || Error::new(codes::MATERIAL_VALUE).with_arg("field", "keys");
    if p.keys.is_empty() || p.keys.len() > MAX_ADDED {
        return Err(unknown());
    }
    let (mut made, mut created) = (Vec::new(), 0);
    for key in &p.keys {
        let entry = materials::find(key).ok_or_else(unknown)?;
        let new = entry.material(&p.language);
        // What the project took before, or has under the same name, is used.
        let there = Library::of(ctx.snapshot());
        let id = match there
            .iter()
            .find(|(_, m)| m.extra.library_key == *key || names::same(&m.name, &new.name))
        {
            Some((id, _)) => id,
            None => {
                created += 1;
                add(ctx, &new)?
            }
        };
        made.push(IdParam(id));
    }
    ensure_valid(ctx)?;
    Ok(MaterialsAdded {
        materials: made,
        created,
    })
}

/// Writes `to` into every layer of every type that names `from`.
fn rename_uses(ctx: &mut Context<'_>, from: &str, to: &str) -> Result<()> {
    for key in types::TYPE_KEYS {
        for object in spatial::objects(ctx.snapshot(), key) {
            let Some(mut layers) = Layers::from_values(&object.values) else {
                continue;
            };
            let mut changed = false;
            for layer in &mut layers.layers {
                if names::same(&layer.material, from) && layer.material != to {
                    to.clone_into(&mut layer.material);
                    changed = true;
                }
            }
            if changed {
                ctx.txn()?.modify(
                    object.id,
                    FieldPath::new("layers"),
                    Some(layers.list_value()),
                )?;
            }
        }
    }
    for object in spatial::objects(ctx.snapshot(), types::COMPONENT) {
        let old = types::text(&object.values, types::component::PART_MATERIALS).unwrap_or_default();
        let new = material::parts_of(old)
            .into_iter()
            .filter(|(_, name)| names::same(name, from))
            .fold(old.to_owned(), |text, (part, _)| {
                material::with_part(&text, part, to)
            });
        if new != old {
            ctx.txn()?.modify(
                object.id,
                FieldPath::new("part_materials"),
                Some(Value::String(new)),
            )?;
        }
    }
    for object in spatial::objects(ctx.snapshot(), types::STAIR) {
        let used = types::text(&object.values, types::stair::TREAD_MATERIAL);
        if used.is_some_and(|name| names::same(name, from) && name != to) {
            ctx.txn()?.modify(
                object.id,
                FieldPath::new("tread_material"),
                Some(Value::String(to.to_owned())),
            )?;
        }
    }
    for key in types::MATERIAL_KEYS {
        for object in spatial::objects(ctx.snapshot(), key) {
            let used = types::material_slot(key).and_then(|at| types::text(&object.values, at));
            if used.is_some_and(|name| names::same(name, from) && name != to) {
                ctx.txn()?.modify(
                    object.id,
                    FieldPath::new("material"),
                    Some(Value::String(to.to_owned())),
                )?;
            }
        }
    }
    Ok(())
}

fn set(ctx: &mut Context<'_>, p: SetMaterial) -> Result<MaterialMade> {
    let id = find(ctx.snapshot(), &p.material)?;
    let object = expect(ctx.snapshot(), id, MATERIAL)?;
    let old = Material::of(&object);
    let mut new = old.clone();
    apply(&mut new, &p.values())?;
    if let Some(name) = &p.name {
        name.trim().clone_into(&mut new.name);
    }
    write(ctx, id, &new)?;
    if new.name != old.name {
        rename_uses(ctx, &old.name, &new.name)?;
    }
    ensure_valid(ctx)?;
    Ok(MaterialMade {
        material: IdParam(id),
    })
}

fn delete(ctx: &mut Context<'_>, p: DeleteMaterial) -> Result<MaterialMade> {
    let id = find(ctx.snapshot(), &p.material)?;
    let object = expect(ctx.snapshot(), id, MATERIAL)?;
    let name = Material::of(&object).name;
    if material::used_names(ctx.snapshot())
        .iter()
        .any(|n| names::same(n, &name))
    {
        let other = p.replacement.as_deref().map(|r| find(ctx.snapshot(), r));
        let other = other.transpose()?.filter(|other| *other != id);
        let Some(other) = other else {
            return Err(Error::new(codes::MATERIAL_IN_USE).with_arg("name", name));
        };
        let other = Material::of(&expect(ctx.snapshot(), other, MATERIAL)?).name;
        rename_uses(ctx, &name, &other)?;
    }
    ctx.txn()?.delete(id)?;
    ensure_valid(ctx)?;
    Ok(MaterialMade {
        material: IdParam(id),
    })
}

/// Makes a material for every layer material that has none.
///
/// # Errors
/// The errors of the transaction.
pub(crate) fn create_missing(ctx: &mut Context<'_>) -> Result<usize> {
    let snapshot = ctx.txn()?.snapshot().clone();
    let library = Library::of(&snapshot);
    let missing: Vec<Material> = material::used_names(&snapshot)
        .iter()
        .filter(|n| library.get(n).is_none())
        .map(|n| Material::guess(n))
        .collect();
    let owner = crate::element_type::project(&snapshot)?;
    for m in &missing {
        create(ctx, MATERIAL, Some(owner), m.values())?;
    }
    Ok(missing.len())
}

fn make_missing(ctx: &mut Context<'_>, _: NoParams) -> Result<MaterialsMade> {
    let created = create_missing(ctx)?;
    ensure_valid(ctx)?;
    Ok(MaterialsMade { created })
}

/// The materials of `snapshot`, by name.
#[must_use]
pub fn rows(snapshot: &Snapshot) -> Vec<MaterialRow> {
    let used = material::used_names(snapshot);
    Library::of(snapshot)
        .iter()
        .map(|(id, m)| MaterialRow {
            id: id.to_string(),
            name: m.name.clone(),
            class: m.class.name().to_owned(),
            color: color_text(m.color),
            transparency: m.transparency,
            cut_pattern: m.cut_pattern.name().to_owned(),
            density: m.density,
            conductivity: m.conductivity,
            carbon_factor: m.carbon_factor,
            unit_cost: m.unit_cost,
            keynote: m.keynote.clone(),
            texture: m.texture.name().to_owned(),
            used: used.iter().any(|n| names::same(n, &m.name)),
        })
        .collect()
}

/// Registers the material commands.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    macro_rules! spec {
        ($id:expr, $label:expr, $description:expr, $run:expr) => {
            CommandSpec::new($id, $label.message_id, $description.message_id, $run)
        };
    }
    registry.register(spec!(
        MATERIAL_CREATE,
        MessageId {
            message_id: "ab-cmd-material-create-label",
        },
        MessageId {
            message_id: "ab-cmd-material-create-description",
        },
        make
    ))?;
    registry.register(spec!(
        MATERIAL_SET,
        MessageId {
            message_id: "ab-cmd-material-set-label",
        },
        MessageId {
            message_id: "ab-cmd-material-set-description",
        },
        set
    ))?;
    registry.register(spec!(
        MATERIAL_DELETE,
        MessageId {
            message_id: "ab-cmd-material-delete-label",
        },
        MessageId {
            message_id: "ab-cmd-material-delete-description",
        },
        delete
    ))?;
    registry.register(spec!(
        MATERIAL_DUPLICATE,
        MessageId {
            message_id: "ab-cmd-material-duplicate-label",
        },
        MessageId {
            message_id: "ab-cmd-material-duplicate-description",
        },
        duplicate
    ))?;
    registry.register(spec!(
        MATERIAL_ADD_FROM_LIBRARY,
        MessageId {
            message_id: "ab-cmd-material-add-from-library-label",
        },
        MessageId {
            message_id: "ab-cmd-material-add-from-library-description",
        },
        add_from_library
    ))?;
    registry.register(spec!(
        MATERIAL_CREATE_MISSING,
        MessageId {
            message_id: "ab-cmd-material-create-missing-label",
        },
        MessageId {
            message_id: "ab-cmd-material-create-missing-description",
        },
        make_missing
    ))?;
    registry.register(
        spec!(
            MATERIAL_LIST,
            MessageId {
                message_id: "ab-cmd-material-list-label",
            },
            MessageId {
                message_id: "ab-cmd-material-list-description",
            },
            |ctx: &mut Context<'_>, _: NoParams| Ok(rows(ctx.snapshot()))
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}
