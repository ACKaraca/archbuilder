//! Materials (`archbuilder.material`): a named record with the graphics a drawing and the 3D view
//! use (color, transparency, cut pattern) and the physical, carbon and cost values that material
//! takeoffs read. A layer of a type names its material by text; the record of that name (compared
//! by [`crate::names::fold`]) supplies the rest, so a layer whose name has no record still works
//! and draws in the default gray.

use std::collections::BTreeMap;

use arc_base::math::Point2;
use arc_base::{Color, ObjectId};
use arc_doc::{Bound, ColorValue, EnumVariant, FieldDecl, Object, Snapshot, Value, ValueType};
use arc_draft::hatch_pattern::PatternLine;
use arc_view::CutFill;

use crate::names;
use crate::spatial;
use crate::texture::{self, Texture};
use crate::types::{self, MATERIAL};

/// Field positions of `archbuilder.material`.
pub mod field {
    /// The name, which layers refer to.
    pub const NAME: usize = 0;
    /// The class.
    pub const CLASS: usize = 1;
    /// The shading color.
    pub const COLOR: usize = 2;
    /// The transparency of the shading, 0 to 1.
    pub const TRANSPARENCY: usize = 3;
    /// The cut pattern.
    pub const CUT_PATTERN: usize = 4;
    /// The color of the cut pattern; absent is the drawing's gray.
    pub const CUT_COLOR: usize = 5;
    /// The surface roughness, 0 to 1.
    pub const ROUGHNESS: usize = 6;
    /// The density in kg per cubic meter.
    pub const DENSITY: usize = 7;
    /// The thermal conductivity in W per meter and kelvin.
    pub const CONDUCTIVITY: usize = 8;
    /// The specific heat capacity in J per kg and kelvin.
    pub const HEAT_CAPACITY: usize = 9;
    /// The embodied carbon in kg of CO2 equivalent per kg.
    pub const CARBON_FACTOR: usize = 10;
    /// The cost of one cubic meter, in the project's currency.
    pub const UNIT_COST: usize = 11;
    /// A description.
    pub const DESCRIPTION: usize = 12;
    /// The key of the keynote of the material.
    pub const KEYNOTE: usize = 13;
    /// What covers its faces in 3D ([`crate::texture::Texture`]).
    pub const TEXTURE: usize = 14;
    /// The width of one repeat in meters; zero is the usual width of the texture.
    pub const TEXTURE_SIZE: usize = 15;
    /// The turn of the texture, in radians counterclockwise.
    pub const TEXTURE_ANGLE: usize = 16;
    /// The file of its picture.
    pub const PICTURE: usize = 17;
    /// How many times more it holds vapor back than still air; zero is the usual value.
    pub const VAPOR_RESISTANCE: usize = 18;
    /// The color of shaded views, when not that of the appearance.
    pub const SHADING_COLOR: usize = 19;
    /// The pattern on the faces that are seen.
    pub const SURFACE_PATTERN: usize = 20;
    /// The color of the surface pattern.
    pub const SURFACE_COLOR: usize = 21;
    /// Whether it shines as a metal.
    pub const METALLIC: usize = 22;
    /// The first of the later texts ([`super::EXTRA_TEXTS`]); the later numbers follow them.
    pub const TEXTS: usize = 23;
}

coded! {
    /// What a material is.
    Class {
        /// Anything else.
        #[default]
        Generic = 0, "generic";
        /// Concrete.
        Concrete = 1, "concrete";
        /// Brick and block.
        Masonry = 2, "masonry";
        /// Steel and other metals.
        Metal = 3, "metal";
        /// Timber and wood panels.
        Wood = 4, "wood";
        /// Thermal insulation.
        Insulation = 5, "insulation";
        /// Gypsum boards and plasterboard.
        Gypsum = 6, "gypsum";
        /// Glass.
        Glass = 7, "glass";
        /// Soil, sand and gravel.
        Earth = 8, "earth";
        /// Plaster, screed, tiles and other finishes.
        Finish = 9, "finish";
        /// Ceiling tiles and panels.
        Ceiling = 10, "ceiling";
        /// Fired clay and porcelain ware.
        Ceramic = 11, "ceramic";
        /// Carpets, fabrics and leather.
        Textile = 12, "textile";
        /// Floor coverings.
        Flooring = 13, "flooring";
        /// Gases.
        Gas = 14, "gas";
        /// Liquids.
        Liquid = 15, "liquid";
        /// Sealants, grouts and what fits nowhere else.
        Misc = 16, "misc";
        /// Paints.
        Paint = 17, "paint";
        /// Plasters and renders.
        Plaster = 18, "plaster";
        /// Plastics.
        Plastic = 19, "plastic";
        /// Natural stone.
        Stone = 20, "stone";
        /// Floor and wall tiles.
        Tile = 21, "tile";
        /// Sheet membranes.
        Membrane = 22, "membrane";
    }
}

coded! {
    /// How the cut face of a material is filled.
    Pattern {
        /// The gray fill of the layer's function, as for a material without a record.
        #[default]
        None = 0, "none";
        /// One solid color.
        Solid = 1, "solid";
        /// Concrete: dashes and dots.
        Concrete = 2, "concrete";
        /// Brick: diagonal lines.
        Brick = 3, "brick";
        /// Soft insulation: a fine diamond.
        InsulationSoft = 4, "insulation_soft";
        /// Rigid insulation: a crossed diagonal.
        InsulationRigid = 5, "insulation_rigid";
        /// Wood: grain dashes.
        Wood = 6, "wood";
        /// Earth: crossed dashes.
        Earth = 7, "earth";
        /// Gravel: dots and short strokes.
        Gravel = 8, "gravel";
        /// Gypsum: a dot grid.
        Gypsum = 9, "gypsum";
        /// Steel: paired diagonals.
        Steel = 10, "steel";
        /// Tiles: a square grid.
        Tile = 11, "tile";
        /// Sand, plaster and screed: sparse dots.
        Sand = 12, "sand";
    }
}

/// `(angle in degrees, origin, shift, spacing, dashes)`: one family of lines in millimeters on
/// the sheet.
type Family = (f64, (f64, f64), f64, f64, &'static [f64]);

impl Pattern {
    /// The line families of the pattern, in millimeters on the sheet; empty for [`Self::None`]
    /// and [`Self::Solid`].
    #[must_use]
    pub const fn families(self) -> &'static [Family] {
        match self {
            Self::None | Self::Solid => &[],
            Self::Concrete => &[
                (45.0, (0.0, 0.0), 1.0, 2.4, &[1.6, -2.2]),
                (-30.0, (0.7, 0.3), 1.3, 1.9, &[0.0, -2.9]),
            ],
            Self::Brick => &[(45.0, (0.0, 0.0), 0.0, 1.4, &[])],
            Self::InsulationSoft => &[
                (60.0, (0.0, 0.0), 0.0, 1.8, &[]),
                (120.0, (0.0, 0.0), 0.0, 1.8, &[]),
            ],
            Self::InsulationRigid => &[
                (45.0, (0.0, 0.0), 0.0, 1.6, &[]),
                (135.0, (0.0, 0.0), 0.0, 4.8, &[]),
            ],
            Self::Wood => &[(20.0, (0.0, 0.0), 1.7, 0.9, &[3.6, -1.0])],
            Self::Earth => &[
                (45.0, (0.0, 0.0), 0.0, 2.6, &[2.0, -1.6]),
                (135.0, (0.0, 0.0), 0.0, 5.2, &[1.4, -2.6]),
            ],
            Self::Gravel => &[
                (15.0, (0.0, 0.0), 1.1, 1.6, &[0.0, -2.1]),
                (60.0, (0.8, 0.5), 0.9, 2.3, &[0.7, -2.4]),
            ],
            Self::Gypsum => &[(0.0, (0.0, 0.0), 0.6, 1.0, &[0.0, -1.2])],
            Self::Steel => &[
                (45.0, (0.0, 0.0), 0.0, 2.2, &[]),
                (45.0, (0.6, 0.0), 0.0, 2.2, &[]),
            ],
            Self::Tile => &[
                (0.0, (0.0, 0.0), 0.0, 2.0, &[]),
                (90.0, (0.0, 0.0), 0.0, 2.0, &[]),
            ],
            Self::Sand => &[(37.0, (0.0, 0.0), 1.2, 1.4, &[0.0, -2.0])],
        }
    }

    /// The pattern lines for a drawing, in millimeters on the sheet.
    #[must_use]
    pub fn lines(self) -> Vec<PatternLine> {
        self.families()
            .iter()
            .map(|&(angle, (x, y), shift, spacing, dashes)| PatternLine {
                angle,
                origin: Point2::new(x, y),
                shift,
                spacing,
                dashes: dashes.to_vec(),
            })
            .collect()
    }
}

/// The gray of a pattern or solid fill without a cut color of its own.
const CUT_GRAY: Color = Color::new(0.55, 0.55, 0.55, 1.0);

/// A material.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    /// The name.
    pub name: String,
    /// The class.
    pub class: Class,
    /// The shading color, linear.
    pub color: Color,
    /// The transparency, 0 to 1.
    pub transparency: f64,
    /// The cut pattern.
    pub cut_pattern: Pattern,
    /// The color of the cut pattern.
    pub cut_color: Option<Color>,
    /// The roughness, 0 to 1.
    pub roughness: f64,
    /// Kilograms per cubic meter; zero is unknown.
    pub density: f64,
    /// Watts per meter and kelvin; zero is unknown.
    pub conductivity: f64,
    /// Joules per kilogram and kelvin; zero is unknown.
    pub heat_capacity: f64,
    /// Kilograms of CO2 equivalent per kilogram.
    pub carbon_factor: f64,
    /// The cost of one cubic meter; zero is unknown.
    pub unit_cost: f64,
    /// A description.
    pub description: String,
    /// The keynote key.
    pub keynote: String,
    /// What covers its faces in 3D.
    pub texture: Texture,
    /// The width of one repeat in meters; zero is the usual width of the texture.
    pub texture_size: f64,
    /// The turn of the texture, in radians counterclockwise.
    pub texture_angle: f64,
    /// How many times more it holds vapor back than still air; zero is the usual value.
    pub vapor_resistance: f64,
    /// What a material got with the library; all absent in older files.
    pub extra: Extra,
}

/// The later values of a material. Every one is absent by default, which looks and counts as a
/// material did before them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Extra {
    /// The color of shaded views; absent is [`Material::color`], the color of the appearance.
    pub shading_color: Option<Color>,
    /// The pattern on the faces that are seen.
    pub surface_pattern: Pattern,
    /// The color of the surface pattern.
    pub surface_color: Option<Color>,
    /// Whether it shines as a metal.
    pub metallic: bool,
    /// The strength of its relief, 0 to 1.
    pub bump: f64,
    /// The light it gives off, in candela per square meter.
    pub emission: f64,
    /// Who makes it.
    pub manufacturer: String,
    /// The model of the product.
    pub product_model: String,
    /// A web address.
    pub url: String,
    /// The mark in drawings and schedules.
    pub mark: String,
    /// Comments.
    pub comments: String,
    /// Words it is found by.
    pub keywords: String,
    /// Where its values come from.
    pub source: String,
    /// The key of the library material it was copied from.
    pub library_key: String,
    /// The thermal emissivity, 0 to 1; zero is unknown.
    pub emissivity: f64,
    /// The porosity, 0 to 1; zero is unknown.
    pub porosity: f64,
    /// The elastic modulus in MPa; zero is unknown.
    pub elastic_modulus: f64,
    /// The characteristic strength in MPa; zero is unknown.
    pub strength: f64,
    /// The thermal expansion in millionths per kelvin; zero is unknown.
    pub thermal_expansion: f64,
}

/// A later text of a material: field name, most bytes and the value.
pub type ExtraText = (&'static str, u64, fn(&mut Extra) -> &mut String);

/// The later texts.
pub const EXTRA_TEXTS: [ExtraText; 8] = [
    ("manufacturer", 256, |e| &mut e.manufacturer),
    ("product_model", 256, |e| &mut e.product_model),
    ("url", 512, |e| &mut e.url),
    ("mark", 64, |e| &mut e.mark),
    ("comments", 2048, |e| &mut e.comments),
    ("keywords", 512, |e| &mut e.keywords),
    ("source", 256, |e| &mut e.source),
    ("library_key", 64, |e| &mut e.library_key),
];

/// A later number of a material: field name, range and the value.
pub type ExtraNumber = (&'static str, (f64, f64), fn(&mut Extra) -> &mut f64);

/// The later numbers.
pub const EXTRA_NUMBERS: [ExtraNumber; 7] = [
    ("bump", UNIT_RANGE, |e| &mut e.bump),
    ("emission", (0.0, 1.0e6), |e| &mut e.emission),
    ("emissivity", UNIT_RANGE, |e| &mut e.emissivity),
    ("porosity", UNIT_RANGE, |e| &mut e.porosity),
    ("elastic_modulus", (0.0, 2.0e6), |e| &mut e.elastic_modulus),
    ("strength", (0.0, 1.0e5), |e| &mut e.strength),
    ("thermal_expansion", (-100.0, 1000.0), |e| {
        &mut e.thermal_expansion
    }),
];

/// The ranges of the numbers of a material: transparency and roughness, density, conductivity,
/// heat capacity, carbon factor and unit cost.
pub const UNIT_RANGE: (f64, f64) = (0.0, 1.0);
/// The range of a density, in kg per cubic meter.
pub const DENSITY_RANGE: (f64, f64) = (0.0, 30_000.0);
/// The range of a thermal conductivity, in W per meter and kelvin.
pub const CONDUCTIVITY_RANGE: (f64, f64) = (0.0, 500.0);
/// The range of a specific heat capacity, in J per kg and kelvin.
pub const HEAT_CAPACITY_RANGE: (f64, f64) = (0.0, 10_000.0);
/// The range of a carbon factor, in kg of CO2 equivalent per kg.
pub const CARBON_RANGE: (f64, f64) = (-100.0, 1000.0);
/// The range of the resistance to vapor, as a multiple of that of still air.
pub const VAPOR_RANGE: (f64, f64) = (0.0, 1.0e7);
/// The range of the cost of a cubic meter.
pub const COST_RANGE: (f64, f64) = (0.0, 1.0e9);

impl Material {
    /// A material of `class` with the usual graphics and physical values of the class.
    #[must_use]
    pub fn of_class(name: &str, class: Class) -> Self {
        // Shading color in linear RGB, pattern, density, conductivity, heat capacity, carbon.
        let (rgb, pattern, density, conductivity, heat, carbon) = match class {
            Class::Generic => ([0.62, 0.58, 0.50], Pattern::None, 0.0, 0.0, 0.0, 0.0),
            Class::Concrete => (
                [0.50, 0.50, 0.48],
                Pattern::Concrete,
                2400.0,
                2.3,
                1000.0,
                0.13,
            ),
            Class::Masonry => (
                [0.45, 0.16, 0.09],
                Pattern::Brick,
                1800.0,
                0.77,
                840.0,
                0.24,
            ),
            Class::Metal => (
                [0.35, 0.38, 0.42],
                Pattern::Steel,
                7850.0,
                50.0,
                470.0,
                1.55,
            ),
            Class::Wood => ([0.40, 0.22, 0.09], Pattern::Wood, 500.0, 0.13, 1600.0, 0.45),
            Class::Insulation => (
                [0.75, 0.60, 0.20],
                Pattern::InsulationSoft,
                40.0,
                0.035,
                1030.0,
                1.28,
            ),
            Class::Gypsum => (
                [0.78, 0.76, 0.72],
                Pattern::Gypsum,
                800.0,
                0.25,
                1000.0,
                0.39,
            ),
            Class::Glass => ([0.45, 0.72, 0.92], Pattern::None, 2500.0, 1.0, 750.0, 1.44),
            Class::Earth => ([0.25, 0.17, 0.10], Pattern::Earth, 1700.0, 1.5, 900.0, 0.02),
            Class::Finish => ([0.72, 0.68, 0.60], Pattern::Sand, 1600.0, 0.8, 1000.0, 0.15),
            Class::Ceiling => ([0.80, 0.80, 0.77], Pattern::Solid, 300.0, 0.05, 1000.0, 1.2),
            Class::Ceramic => ([0.45, 0.20, 0.12], Pattern::Brick, 2000.0, 1.0, 840.0, 0.5),
            Class::Textile => ([0.30, 0.30, 0.30], Pattern::Solid, 200.0, 0.06, 1300.0, 3.0),
            Class::Flooring => ([0.45, 0.35, 0.22], Pattern::Solid, 1200.0, 0.2, 1400.0, 2.0),
            Class::Gas => ([0.70, 0.80, 0.90], Pattern::None, 1.2, 0.025, 1005.0, 0.0),
            Class::Liquid => ([0.10, 0.30, 0.50], Pattern::None, 1000.0, 0.6, 4180.0, 0.0),
            Class::Misc => ([0.50, 0.50, 0.50], Pattern::Solid, 1000.0, 0.2, 1000.0, 1.0),
            Class::Paint => ([0.80, 0.80, 0.78], Pattern::Solid, 1400.0, 0.5, 1000.0, 2.5),
            Class::Plaster => ([0.72, 0.68, 0.60], Pattern::Sand, 1600.0, 0.8, 1000.0, 0.15),
            Class::Plastic => ([0.60, 0.62, 0.65], Pattern::Solid, 1300.0, 0.2, 1400.0, 3.0),
            Class::Stone => (
                [0.50, 0.46, 0.38],
                Pattern::Solid,
                2600.0,
                2.3,
                1000.0,
                0.08,
            ),
            Class::Tile => ([0.70, 0.68, 0.65], Pattern::Tile, 2300.0, 1.3, 840.0, 0.7),
            Class::Membrane => ([0.03, 0.03, 0.03], Pattern::Solid, 1100.0, 0.2, 1400.0, 2.5),
        };
        Self {
            name: name.trim().to_owned(),
            class,
            color: Color::new(rgb[0], rgb[1], rgb[2], 1.0),
            transparency: if class == Class::Glass { 0.65 } else { 0.0 },
            cut_pattern: pattern,
            cut_color: None,
            roughness: 0.8,
            density,
            conductivity,
            heat_capacity: heat,
            carbon_factor: carbon,
            unit_cost: 0.0,
            description: String::new(),
            keynote: String::new(),
            texture: Texture::None,
            texture_size: 0.0,
            texture_angle: 0.0,
            vapor_resistance: 0.0,
            extra: Extra::default(),
        }
    }

    /// The material a layer's material name suggests: its class and pattern from words of the
    /// name in English or Turkish. A name that says nothing is a generic material.
    #[must_use]
    pub fn guess(name: &str) -> Self {
        // In order: the first word found decides, so "concrete block" is a block and
        // "insulated rafters" are insulation.
        const WORDS: &[(&[&str], Class, Option<Pattern>)] = &[
            (&["air", "hava"], Class::Generic, None),
            (
                &["barrier", "membrane", "kesici", "örtü"],
                Class::Generic,
                None,
            ),
            (
                &["rigid", "xps", "eps", "sert yalıtım", "köpük"],
                Class::Insulation,
                Some(Pattern::InsulationRigid),
            ),
            (
                &["insulat", "yalıtım", "wool", "yünü"],
                Class::Insulation,
                None,
            ),
            (
                &["gypsum", "plasterboard", "alçı", "board", "levha"],
                Class::Gypsum,
                None,
            ),
            (
                &["brick", "block", "masonry", "tuğla", "blok", "briket"],
                Class::Masonry,
                None,
            ),
            (&["concrete", "beton"], Class::Concrete, None),
            (
                &["steel", "metal", "çelik", "alumin", "alümin"],
                Class::Metal,
                None,
            ),
            (
                &["wood", "timber", "batten", "ahşap", "çıta", "parke"],
                Class::Wood,
                None,
            ),
            (&["glass", "cam"], Class::Glass, None),
            (
                &["tile", "karo", "kiremit", "seramik", "fayans"],
                Class::Finish,
                Some(Pattern::Tile),
            ),
            (
                &["gravel", "çakıl", "mıcır"],
                Class::Earth,
                Some(Pattern::Gravel),
            ),
            (&["sand", "kum"], Class::Earth, Some(Pattern::Sand)),
            (&["earth", "soil", "toprak", "dolgu"], Class::Earth, None),
            (
                &["plaster", "screed", "finish", "sıva", "şap", "kaplama"],
                Class::Finish,
                None,
            ),
        ];
        let folded = names::fold(name);
        // A short word ("air", "cam", "kum", "sand") matches whole words only.
        let has = |word: &str| {
            let word = names::fold(word);
            if word.chars().count() > 4 {
                folded.contains(&word)
            } else {
                folded
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|w| w == word)
            }
        };
        let found = WORDS
            .iter()
            .find(|(words, _, _)| words.iter().any(|w| has(w)));
        let mut out = Self::of_class(name, found.map_or(Class::Generic, |f| f.1));
        if let Some((_, _, Some(pattern))) = found {
            out.cut_pattern = *pattern;
        }
        out.layered()
    }

    /// The physical values of a layer that is not solid: studs with air or insulation between them
    /// count as the whole layer, and an air gap keeps heat as still air does. Only the values the
    /// class or an older version gave are replaced.
    fn layered(mut self) -> Self {
        let folded = names::fold(&self.name);
        let has = |words: &[&str]| words.iter().any(|w| folded.contains(&names::fold(w)));
        let whole = |words: &[&str]| {
            folded
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| words.iter().any(|x| names::fold(x) == w))
        };
        if self.class == Class::Metal
            && self.density.to_bits() == 7850.0_f64.to_bits()
            && has(&["stud", "dikme"])
        {
            (self.density, self.conductivity) = (70.0, 0.4);
        } else if self.class == Class::Generic
            && self.density <= 0.0
            && self.conductivity <= 0.0
            && whole(&["air", "hava"])
        {
            (self.density, self.conductivity, self.heat_capacity) = (1.2, 0.2, 1005.0);
        }
        self
    }

    /// The material stored in `object`.
    #[must_use]
    pub fn of(object: &Object) -> Self {
        let v = &object.values;
        let number = |at: usize| match v.get(at) {
            Some(Some(Value::F64(x))) => *x,
            _ => 0.0,
        };
        let color = |at: usize| match v.get(at) {
            Some(Some(Value::Color(c))) => Some(c.rgba),
            _ => None,
        };
        let text = |at: usize| types::text(v, at).unwrap_or_default().to_owned();
        Self {
            name: text(field::NAME),
            class: Class::of_field(v, field::CLASS),
            color: color(field::COLOR).unwrap_or(CUT_GRAY),
            transparency: number(field::TRANSPARENCY),
            cut_pattern: Pattern::of_field(v, field::CUT_PATTERN),
            cut_color: color(field::CUT_COLOR),
            roughness: number(field::ROUGHNESS),
            density: number(field::DENSITY),
            conductivity: number(field::CONDUCTIVITY),
            heat_capacity: number(field::HEAT_CAPACITY),
            carbon_factor: number(field::CARBON_FACTOR),
            unit_cost: number(field::UNIT_COST),
            description: text(field::DESCRIPTION),
            keynote: text(field::KEYNOTE),
            texture: Texture::of_field(v, field::TEXTURE),
            texture_size: number(field::TEXTURE_SIZE),
            texture_angle: number(field::TEXTURE_ANGLE),
            vapor_resistance: number(field::VAPOR_RESISTANCE),
            extra: Extra::of(v),
        }
        .layered()
    }

    /// The values that stand behind the picture in the record, by field name; absent ones are
    /// not written.
    #[must_use]
    pub fn late_values(&self) -> Vec<(&'static str, Option<Value>)> {
        let mut extra = self.extra.clone();
        let vapor = self.vapor_resistance;
        let mut out = vec![(
            "vapor_resistance",
            (vapor > 0.0).then_some(Value::F64(vapor)),
        )];
        out.push(("shading_color", extra.shading_color.map(color_value)));
        let pattern = extra.surface_pattern;
        out.push((
            "surface_pattern",
            (pattern != Pattern::None).then(|| Value::Enum(pattern.code())),
        ));
        out.push(("surface_color", extra.surface_color.map(color_value)));
        out.push(("metallic", extra.metallic.then_some(Value::Bool(true))));
        for (name, _, at) in EXTRA_TEXTS {
            let text = at(&mut extra).trim();
            out.push((name, (!text.is_empty()).then(|| Value::String(text.into()))));
        }
        for (name, _, at) in EXTRA_NUMBERS {
            let x = *at(&mut extra);
            out.push((name, (x.abs() > 0.0).then_some(Value::F64(x))));
        }
        out
    }

    /// The values of the record, but for its picture and the later ones ([`Self::late_values`]).
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        let color = color_value;
        let text = |t: &str| {
            let t = t.trim();
            (!t.is_empty()).then(|| Value::String(t.to_owned()))
        };
        vec![
            Some(Value::String(self.name.trim().to_owned())),
            Some(Value::Enum(self.class.code())),
            Some(color(self.color)),
            Some(Value::F64(self.transparency)),
            Some(Value::Enum(self.cut_pattern.code())),
            self.cut_color.map(color),
            Some(Value::F64(self.roughness)),
            Some(Value::F64(self.density)),
            Some(Value::F64(self.conductivity)),
            Some(Value::F64(self.heat_capacity)),
            Some(Value::F64(self.carbon_factor)),
            Some(Value::F64(self.unit_cost)),
            text(&self.description),
            text(&self.keynote),
            Some(Value::Enum(self.texture.code())),
            Some(Value::F64(self.texture_size)),
            Some(Value::F64(self.texture_angle)),
        ]
    }

    /// The shading color with the transparency as its alpha.
    #[must_use]
    pub fn shade(&self) -> Color {
        // Narrowing is the intent: a color channel needs no more precision.
        #[expect(clippy::cast_possible_truncation, reason = "an alpha in [0, 1]")]
        let a = (1.0 - self.transparency.clamp(0.0, 1.0)) as f32;
        Color {
            a,
            ..self.extra.shading_color.unwrap_or(self.color)
        }
    }

    /// The fill of the material's cut face in a drawing at the scale denominator `scale`;
    /// `None` keeps the drawing's default fill.
    #[must_use]
    pub fn cut_fill(&self, scale: f64) -> Option<CutFill> {
        let color = self.cut_color.unwrap_or(CUT_GRAY);
        match self.cut_pattern {
            Pattern::None => None,
            Pattern::Solid => Some(CutFill::solid(color)),
            // A millimeter on the sheet is `scale / 1000` meters in the model.
            pattern => Some(CutFill::pattern(
                pattern.lines(),
                scale.max(1.0) / 1000.0,
                0.0,
                color,
            )),
        }
    }
}

impl Extra {
    fn of(v: &[Option<Value>]) -> Self {
        let color = |at: usize| match v.get(at) {
            Some(Some(Value::Color(c))) => Some(c.rgba),
            _ => None,
        };
        let mut out = Self {
            shading_color: color(field::SHADING_COLOR),
            surface_pattern: Pattern::of_field(v, field::SURFACE_PATTERN),
            surface_color: color(field::SURFACE_COLOR),
            metallic: matches!(v.get(field::METALLIC), Some(Some(Value::Bool(true)))),
            ..Self::default()
        };
        for (k, (_, _, at)) in (field::TEXTS..).zip(EXTRA_TEXTS) {
            types::text(v, k)
                .unwrap_or_default()
                .clone_into(at(&mut out));
        }
        for (k, (_, _, at)) in (field::TEXTS + EXTRA_TEXTS.len()..).zip(EXTRA_NUMBERS) {
            if let Some(Some(Value::F64(x))) = v.get(k) {
                *at(&mut out) = *x;
            }
        }
        out
    }
}

fn color_value(rgba: Color) -> Value {
    Value::Color(Box::new(ColorValue { rgba, source: None }))
}

/// The materials of a document, looked up by name.
#[derive(Debug, Clone, Default)]
pub struct Library(BTreeMap<String, (ObjectId, Material)>);

impl Library {
    /// The materials of `snapshot`.
    #[must_use]
    pub fn of(snapshot: &Snapshot) -> Self {
        Self(
            spatial::objects(snapshot, MATERIAL)
                .into_iter()
                .map(|o| {
                    let material = Material::of(&o);
                    (names::fold(&material.name), (o.id, material))
                })
                .collect(),
        )
    }

    /// A library of `materials` outside any document.
    #[cfg(test)]
    pub(crate) fn with(materials: impl IntoIterator<Item = Material>) -> Self {
        let id = <ObjectId as arc_base::id::Identifier>::from_u128(1);
        let named = materials
            .into_iter()
            .map(|m| (names::fold(&m.name), (id, m)));
        Self(named.collect())
    }

    /// The material named `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Material> {
        self.0.get(&names::fold(name)).map(|(_, m)| m)
    }

    /// The record of the material named `name`.
    #[must_use]
    pub fn id(&self, name: &str) -> Option<ObjectId> {
        self.0.get(&names::fold(name)).map(|(id, _)| *id)
    }

    /// Whether there is no material.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The materials by name.
    pub fn iter(&self) -> impl Iterator<Item = (ObjectId, &Material)> {
        self.0.values().map(|(id, m)| (*id, m))
    }
}

/// The material name of the first layer of the type of `object` that has a thickness: the top of
/// a floor, the outside of a roof. Empty without one.
#[must_use]
pub fn face_material(
    snapshot: &Snapshot,
    kind: crate::element_type::TypeKind,
    values: &[Option<Value>],
) -> String {
    crate::element_type::type_of(snapshot, kind, values)
        .and_then(|t| crate::element_type::Layers::from_values(&t.values))
        .and_then(|l| l.layers.into_iter().find(|l| l.thickness > 1.0e-9))
        .map(|l| l.material)
        .unwrap_or_default()
}

/// The name of the one material of `object`, an element of the type `key`: its own, else that of
/// its section. Empty without one.
#[must_use]
pub fn element_material(snapshot: &Snapshot, key: &str, object: &Object) -> String {
    let own = types::material_slot(key).and_then(|at| types::text(&object.values, at));
    if let Some(own) = own.filter(|n| !n.trim().is_empty()) {
        return own.to_owned();
    }
    let section = match key {
        types::COLUMN => types::column::SECTION,
        types::BEAM => types::beam::SECTION,
        _ => return String::new(),
    };
    let Some(Some(Value::Reference(id))) = object.values.get(section) else {
        return String::new();
    };
    crate::structural::section(snapshot, *id)
        .map(|s| s.material)
        .unwrap_or_default()
}

/// The most bytes of the text of [`parts_of`].
pub const PARTS_BYTES: u64 = 4096;

/// The materials of the parts of a component, `(part, material)`, from the text
/// `part: material; part: material`. A part is a material slot of its family.
#[must_use]
pub fn parts_of(text: &str) -> Vec<(&str, &str)> {
    text.split(';')
        .filter_map(|p| p.split_once(':'))
        .map(|(part, name)| (part.trim(), name.trim()))
        .filter(|(part, name)| !part.is_empty() && !name.is_empty())
        .collect()
}

/// `text` ([`parts_of`]) with the material of `part` set to `name`; none when `name` is empty.
#[must_use]
pub fn with_part(text: &str, part: &str, name: &str) -> String {
    let mut parts = parts_of(text);
    parts.retain(|(p, _)| *p != part);
    parts.push((part, name));
    let parts: Vec<String> = parts
        .into_iter()
        .filter(|(_, n)| !n.is_empty())
        .map(|(p, n)| format!("{p}: {n}"))
        .collect();
    parts.join("; ")
}

/// The name of the material of the part `slot` of the component `object`: its own, that of the
/// whole component, else `slot` itself, which a family may name like a material.
#[must_use]
pub fn part_material(object: &Object, slot: &str) -> String {
    let text = |at| types::text(&object.values, at).unwrap_or_default();
    parts_of(text(types::component::PART_MATERIALS))
        .into_iter()
        .find(|(part, _)| *part == slot)
        .map(|(_, name)| name)
        .or_else(|| Some(text(types::component::MATERIAL).trim()).filter(|n| !n.is_empty()))
        .unwrap_or(slot)
        .to_owned()
}

/// The names of every material that a layer of a layered type or an element uses, each once, in
/// name order.
#[must_use]
pub fn used_names(snapshot: &Snapshot) -> Vec<String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for key in types::MATERIAL_KEYS {
        for object in spatial::objects(snapshot, key) {
            let name = types::material_slot(key)
                .and_then(|at| types::text(&object.values, at))
                .unwrap_or_default()
                .trim();
            if !name.is_empty() {
                out.entry(names::fold(name))
                    .or_insert_with(|| name.to_owned());
            }
        }
    }
    for object in spatial::objects(snapshot, types::STAIR) {
        let name = types::text(&object.values, types::stair::TREAD_MATERIAL).unwrap_or_default();
        if !name.trim().is_empty() {
            out.entry(names::fold(name.trim()))
                .or_insert_with(|| name.trim().to_owned());
        }
    }
    for object in spatial::objects(snapshot, types::COMPONENT) {
        let text = types::text(&object.values, types::component::PART_MATERIALS);
        for (_, name) in parts_of(text.unwrap_or_default()) {
            out.entry(names::fold(name))
                .or_insert_with(|| name.to_owned());
        }
    }
    for key in types::TYPE_KEYS {
        for object in spatial::objects(snapshot, key) {
            if let Some(layers) = crate::element_type::Layers::from_values(&object.values) {
                for layer in layers.layers {
                    let name = layer.material.trim();
                    if !name.is_empty() {
                        out.entry(names::fold(name))
                            .or_insert_with(|| name.to_owned());
                    }
                }
            }
        }
    }
    out.into_values().collect()
}

/// The declaration of the record's fields.
#[must_use]
pub fn fields() -> Vec<FieldDecl> {
    let choice = |name: &str, variants: Vec<EnumVariant>| {
        FieldDecl::new(name, ValueType::Enum(variants))
            .with_default(Value::Enum(0))
            .in_aspect("data")
    };
    let number = |name: &str, (min, max): (f64, f64)| {
        FieldDecl::new(name, ValueType::F64)
            .with_default(Value::F64(0.0))
            .with_bound(Bound::Real { min, max })
            .in_aspect("data")
    };
    let text = |name: &str, max: u64| {
        FieldDecl::new(name, ValueType::String)
            .optional()
            .with_bound(Bound::Length { max })
            .in_aspect("identity")
    };
    vec![
        types::name_field("identity"),
        choice(
            "class",
            Class::ALL
                .iter()
                .map(|c| EnumVariant::new(c.name(), c.code()))
                .collect(),
        ),
        FieldDecl::new("color", ValueType::Color).in_aspect("data"),
        number("transparency", UNIT_RANGE),
        choice(
            "cut_pattern",
            Pattern::ALL
                .iter()
                .map(|p| EnumVariant::new(p.name(), p.code()))
                .collect(),
        ),
        FieldDecl::new("cut_color", ValueType::Color)
            .optional()
            .in_aspect("data"),
        number("roughness", UNIT_RANGE),
        number("density", DENSITY_RANGE),
        number("conductivity", CONDUCTIVITY_RANGE),
        number("heat_capacity", HEAT_CAPACITY_RANGE),
        number("carbon_factor", CARBON_RANGE),
        number("unit_cost", COST_RANGE),
        text("description", 512),
        text("keynote", 64),
    ]
}

/// The fields a material got later.
pub(crate) fn texture_fields() -> Vec<FieldDecl> {
    let number = |name: &str, (min, max): (f64, f64)| {
        FieldDecl::new(name, ValueType::F64)
            .with_default(Value::F64(0.0))
            .with_bound(Bound::Real { min, max })
            .in_aspect("data")
    };
    let turn = std::f64::consts::TAU;
    vec![
        FieldDecl::new(
            "texture",
            ValueType::Enum(
                Texture::ALL
                    .iter()
                    .map(|t| EnumVariant::new(t.name(), t.code()))
                    .collect(),
            ),
        )
        .with_default(Value::Enum(0))
        .in_aspect("data"),
        number("texture_size", texture::SIZE_RANGE),
        number("texture_angle", (-turn, turn)),
        FieldDecl::new(
            "picture",
            ValueType::Geometry(arc_doc::GeometryEncoding {
                name: texture::ENCODING.0.to_owned(),
                version: texture::ENCODING.1,
            }),
        )
        .optional()
        .in_aspect("data"),
    ]
}

/// The field of what holds vapor back, later still.
pub(crate) fn vapor_field() -> FieldDecl {
    FieldDecl::new("vapor_resistance", ValueType::F64)
        .optional()
        .with_bound(Bound::Real {
            min: VAPOR_RANGE.0,
            max: VAPOR_RANGE.1,
        })
        .in_aspect("data")
}

/// The fields of the library of materials, later again.
pub(crate) fn library_fields() -> Vec<FieldDecl> {
    let color = |name: &str| {
        FieldDecl::new(name, ValueType::Color)
            .optional()
            .in_aspect("data")
    };
    let mut out = vec![
        color("shading_color"),
        FieldDecl::new(
            "surface_pattern",
            ValueType::Enum(
                Pattern::ALL
                    .iter()
                    .map(|p| EnumVariant::new(p.name(), p.code()))
                    .collect(),
            ),
        )
        .optional()
        .in_aspect("data"),
        color("surface_color"),
        FieldDecl::new("metallic", ValueType::Bool)
            .optional()
            .in_aspect("data"),
    ];
    out.extend(EXTRA_TEXTS.iter().map(|(name, max, _)| {
        FieldDecl::new(*name, ValueType::String)
            .optional()
            .with_bound(Bound::Length { max: *max })
            .in_aspect("identity")
    }));
    out.extend(EXTRA_NUMBERS.iter().map(|(name, (min, max), _)| {
        FieldDecl::new(*name, ValueType::F64)
            .optional()
            .with_bound(Bound::Real {
                min: *min,
                max: *max,
            })
            .in_aspect("data")
    }));
    out
}

#[cfg(test)]
mod tests {
    use arc_base::id::Identifier;

    use super::*;

    #[test]
    fn a_name_suggests_its_class_in_both_languages() {
        for (name, class, pattern) in [
            ("Concrete block", Class::Masonry, Pattern::Brick),
            ("Beton", Class::Concrete, Pattern::Concrete),
            ("BETON BLOK", Class::Masonry, Pattern::Brick),
            ("Tuğla", Class::Masonry, Pattern::Brick),
            ("Yalıtım", Class::Insulation, Pattern::InsulationSoft),
            ("Alçı levha", Class::Gypsum, Pattern::Gypsum),
            ("Air gap", Class::Generic, Pattern::None),
            ("Buhar kesici", Class::Generic, Pattern::None),
            ("Camera", Class::Generic, Pattern::None),
            ("Sıva", Class::Finish, Pattern::Sand),
        ] {
            let m = Material::guess(name);
            assert_eq!((m.class, m.cut_pattern), (class, pattern), "{name}");
        }
    }

    #[test]
    fn studs_and_air_gaps_are_not_solid() {
        let studs = Material::guess("Çelik dikme");
        assert!(studs.class == Class::Metal && studs.density < 100.0);
        assert!(Material::guess("Structural steel").density > 7000.0);
        assert!(Material::guess("Air gap").conductivity > 0.0);
        let own = Material {
            density: 90.0,
            ..studs
        };
        assert!((own.layered().density - 90.0).abs() < 1e-9);
    }

    #[test]
    fn every_pattern_is_a_valid_hatch() {
        for pattern in Pattern::ALL {
            for line in pattern.lines() {
                assert!(line.spacing.abs() > 0.0);
                assert!(line.dashes.is_empty() || line.dashes.iter().any(|d| *d != 0.0));
            }
            let drawn = !matches!(pattern, Pattern::None | Pattern::Solid);
            assert_eq!(drawn, !pattern.lines().is_empty(), "{pattern:?}");
        }
    }

    #[test]
    fn a_record_round_trips() {
        let mut m = Material::of_class("Wool", Class::Insulation);
        m.cut_color = Some(Color::new(0.5, 0.25, 0.0, 1.0));
        m.keynote = "07.21".to_owned();
        let object = Object::new(
            ObjectId::from_u128(1),
            arc_doc::SchemaVersion::new(1, 0),
            arc_doc::Header::default(),
            m.values(),
        );
        assert_eq!(Material::of(&object), m);
    }
}
