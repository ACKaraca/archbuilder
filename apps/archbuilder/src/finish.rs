//! How a face takes light in the realistic style: the one place that turns a material, or the kind
//! of a part without one, into the renderer's surface values.

use arc_base::Color;
use arc_gpu::{Finish, MeshInstance};
use archbuilder_model::material::{Class, Material};
use archbuilder_model::texture::Texture;

/// The roughness of a new material record; such a record says nothing about its surface yet.
const UNSET: f64 = 0.8;

/// The usual surface of a kind of material.
pub(crate) const fn of_class(class: Class) -> Finish {
    let (roughness, metallic, bump) = match class {
        Class::Glass | Class::Liquid | Class::Gas => (0.05, 0.0, 0.0),
        Class::Metal => (0.35, 1.0, 0.0),
        Class::Ceramic | Class::Tile => (0.3, 0.0, 0.3),
        Class::Plastic => (0.4, 0.0, 0.0),
        Class::Stone => (0.6, 0.0, 0.3),
        Class::Flooring => (0.5, 0.0, 0.2),
        Class::Wood => (0.5, 0.0, 0.3),
        Class::Concrete => (0.85, 0.0, 0.4),
        Class::Masonry => (0.9, 0.0, 0.7),
        Class::Earth => (0.95, 0.0, 0.5),
        _ => (0.9, 0.0, 0.3),
    };
    Finish {
        roughness,
        metallic,
        bump,
        emission: 0.0,
    }
}

/// The light of a white face in full sun, in candela per square meter: an emission of one.
const SUNLIT: f64 = 32_000.0;

/// The surface of `material`. A material of the library says all of it. In one that was made by
/// hand, a value nobody set (roughness of a new record, no metal, no relief) is that of its kind.
pub(crate) fn of(material: &Material) -> Finish {
    let kind = of_class(material.class);
    let extra = &material.extra;
    let complete = !extra.library_key.is_empty();
    #[expect(clippy::cast_possible_truncation, reason = "a number in [0, 1]")]
    let unit = |value: f64| value.clamp(0.0, 1.0) as f32;
    Finish {
        roughness: if !complete && (material.roughness - UNSET).abs() < 1e-9 {
            kind.roughness
        } else {
            unit(material.roughness)
        },
        metallic: if extra.metallic {
            1.0
        } else if complete {
            0.0
        } else {
            kind.metallic
        },
        // Relief comes from the brightness of the texture, so a plain face has none.
        bump: if material.texture == Texture::None {
            0.0
        } else if complete || extra.bump > 0.0 {
            unit(extra.bump)
        } else {
            kind.bump
        },
        emission: unit(extra.emission / SUNLIT),
    }
}

/// The surface of a part without a material, by its color alone: what is seen through is glass.
pub(crate) fn of_color(color: Color) -> Finish {
    if color.a < 1.0 {
        of_class(Class::Glass)
    } else {
        Finish::DEFAULT
    }
}

/// An instance of a part of `class` in `color`.
pub(crate) fn instance(color: Color, class: Class) -> MeshInstance {
    let mut instance = MeshInstance::new(color);
    instance.finish = of_class(class);
    instance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_differ_and_a_record_that_says_its_roughness_is_heard() {
        let metal = of(&Material::of_class("steel", Class::Metal));
        let plaster = of(&Material::of_class("plaster", Class::Finish));
        assert!(metal.metallic > plaster.metallic && metal.roughness < plaster.roughness);
        let polished = Material {
            roughness: 0.1,
            ..Material::of_class("stone", Class::Masonry)
        };
        assert!((of(&polished).roughness - 0.1).abs() < 1e-6);
        let mut painted = Material::of_class("painted", Class::Metal);
        painted.extra.library_key = "painted".to_owned();
        assert!(of(&painted).metallic == 0.0 && metal.metallic == 1.0);
    }
}
