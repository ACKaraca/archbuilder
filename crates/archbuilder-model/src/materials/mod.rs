//! The starter library of materials: generic textbook materials that ship with the product and
//! are copied into a project when they are used. The data is `starter.tsv`, checked when read; a
//! row that does not read is left out, and a test reads them all.

use std::sync::OnceLock;

use arc_base::Color;

use crate::material::{Class, EXTRA_NUMBERS, Material, Pattern};
use crate::texture::Texture;

const DATA: &str = include_str!("starter.tsv");

/// One material of the library.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The stable key.
    pub key: &'static str,
    /// The English name, description.
    en: [&'static str; 2],
    /// The Turkish name, description.
    tr: [&'static str; 2],
    /// The values, without name and description.
    material: Material,
}

impl Entry {
    /// The name in `language` (`tr` or `tr-TR`; any other is English).
    #[must_use]
    pub fn name(&self, language: &str) -> &'static str {
        if language.starts_with("tr") {
            self.tr[0]
        } else {
            self.en[0]
        }
    }

    /// The material as a project takes it, in `language`.
    #[must_use]
    pub fn material(&self, language: &str) -> Material {
        let text = if language.starts_with("tr") {
            self.tr
        } else {
            self.en
        };
        let mut out = self.material.clone();
        text[0].clone_into(&mut out.name);
        text[1].clone_into(&mut out.description);
        out
    }

    /// Whether the name in either language or a keyword holds `folded` ([`crate::names::fold`]).
    #[must_use]
    pub fn matches(&self, folded: &str) -> bool {
        [self.en[0], self.tr[0], &self.material.extra.keywords]
            .iter()
            .any(|t| crate::names::fold(t).contains(folded))
    }

    /// The class.
    #[must_use]
    pub fn class(&self) -> Class {
        self.material.class
    }
}

/// The library, in the order of the file.
#[must_use]
pub fn starter() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let mut lines = DATA.lines();
        let head: Vec<&str> = lines.next().unwrap_or_default().split('\t').collect();
        lines.filter_map(|line| entry(&head, line)).collect()
    })
}

/// The entry of `key`.
#[must_use]
pub fn find(key: &str) -> Option<&'static Entry> {
    starter().iter().find(|e| e.key == key)
}

/// The linear color of `#rrggbb`.
fn color(text: &str) -> Option<Color> {
    let hex = text.strip_prefix('#').filter(|h| h.len() == 6)?;
    let channel = |at: usize| {
        let byte = u8::from_str_radix(hex.get(at..at + 2)?, 16).ok()?;
        let s = f32::from(byte) / 255.0;
        Some(if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        })
    };
    Some(Color::new(channel(0)?, channel(2)?, channel(4)?, 1.0))
}

fn entry(head: &[&str], line: &'static str) -> Option<Entry> {
    let cells: Vec<&'static str> = line.split('\t').collect();
    if cells.len() != head.len() {
        return None;
    }
    let cell = |name: &str| {
        let at = head.iter().position(|h| *h == name)?;
        cells.get(at).copied()
    };
    let number = |name: &str, (low, high): (f64, f64)| {
        let x: f64 = cell(name)?.parse().ok()?;
        (x >= low && x <= high).then_some(x)
    };
    let pattern = |name: &str| {
        let text = cell(name)?;
        Pattern::ALL.into_iter().find(|p| p.name() == text)
    };
    let class = cell("class")?;
    let class = Class::ALL.into_iter().find(|c| c.name() == class)?;
    let texture = cell("texture")?;
    let mut m = Material::of_class("", class);
    m.color = color(cell("color")?)?;
    m.transparency = number("transparency", crate::material::UNIT_RANGE)?;
    m.roughness = number("roughness", crate::material::UNIT_RANGE)?;
    m.texture = Texture::ALL.into_iter().find(|t| t.name() == texture)?;
    m.texture_size = number("texture_size", crate::texture::SIZE_RANGE)?;
    m.cut_pattern = pattern("cut_pattern")?;
    m.cut_color = match cell("cut_color")? {
        "" => None,
        c => Some(color(c)?),
    };
    m.density = number("density", crate::material::DENSITY_RANGE)?;
    m.conductivity = number("conductivity", crate::material::CONDUCTIVITY_RANGE)?;
    m.heat_capacity = number("heat_capacity", crate::material::HEAT_CAPACITY_RANGE)?;
    m.carbon_factor = number("carbon_factor", crate::material::CARBON_RANGE)?;
    m.vapor_resistance = number("vapor_resistance", crate::material::VAPOR_RANGE)?;
    m.extra.surface_pattern = pattern("surface_pattern")?;
    m.extra.metallic = number("metallic", (0.0, 1.0))? >= 0.5;
    for (name, range, at) in EXTRA_NUMBERS {
        *at(&mut m.extra) = number(name, range)?;
    }
    let key = cell("key")?;
    key.clone_into(&mut m.extra.library_key);
    cell("keywords")?.clone_into(&mut m.extra.keywords);
    Some(Entry {
        key,
        en: [cell("name_en")?, cell("description_en")?],
        tr: [cell("name_tr")?, cell("description_tr")?],
        material: m,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_of_the_library_reads_with_names_of_its_own() {
        let entries = starter();
        assert_eq!(entries.len(), DATA.lines().count() - 1);
        for language in ["en", "tr"] {
            let names: std::collections::BTreeSet<String> = entries
                .iter()
                .map(|e| crate::names::fold(e.name(language)))
                .collect();
            assert_eq!(names.len(), entries.len(), "{language}");
        }
        for class in Class::ALL {
            let generic = matches!(class, Class::Generic | Class::Finish);
            assert!(
                generic || entries.iter().any(|e| e.class() == class),
                "{class:?}"
            );
        }
    }
}
