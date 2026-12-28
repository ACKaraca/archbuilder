//! Starter definitions per category (ADR 0009, unit 12): the canonical text of a definition that
//! the family editor opens as a new family, so a person edits a working family instead of an empty
//! page. Each text reads and publishes as it stands (a test checks it).

use super::def::Category;

/// The starter text of `category`, when the editor has one: doors and windows are hosted by
/// walls, furniture, casework and generic models stand freely.
#[must_use]
pub fn starter(category: Category) -> Option<&'static str> {
    match category {
        Category::Door => Some(include_str!("templates/door.txt")),
        Category::Window => Some(include_str!("templates/window.txt")),
        Category::Furniture => Some(include_str!("templates/furniture.txt")),
        Category::Casework => Some(include_str!("templates/casework.txt")),
        Category::GenericModel => Some(include_str!("templates/generic.txt")),
        _ => None,
    }
}

/// The starter of a family that adapts to the points it is placed between: its instance parameter
/// `Length` takes their distance.
#[must_use]
pub const fn adaptive() -> &'static str {
    include_str!("templates/adaptive.txt")
}

/// The categories with a starter, in the order the editor lists them.
pub const STARTER_CATEGORIES: [Category; 5] = [
    Category::Door,
    Category::Window,
    Category::Furniture,
    Category::Casework,
    Category::GenericModel,
];

#[cfg(test)]
mod tests {
    use super::super::def::{Definition, Version};
    use super::super::package::publish;
    use super::{STARTER_CATEGORIES, starter};
    use crate::family::eval::Inputs;
    use std::collections::BTreeMap;

    const EMPTY: &BTreeMap<String, crate::expr::Stored> = &BTreeMap::new();
    const NOTHING: Inputs<'static> = Inputs {
        type_name: None,
        instance: EMPTY,
        variables: &|_| None,
        children: &|_, _| None,
    };

    #[test]
    fn every_starter_reads_publishes_and_round_trips() {
        for category in STARTER_CATEGORIES {
            let text = starter(category).expect("a starter per listed category");
            let definition = Definition::from_text(text).expect("the starter reads");
            assert_eq!(definition.header.category, category);
            let version = Version {
                major: 1,
                minor: 0,
                patch: 0,
            };
            let published = publish(&definition, None, version).expect("publishes");
            let again = Definition::from_text(&published.text).expect("re-reads");
            assert_eq!(again.to_text().unwrap(), published.text);
        }
    }

    #[test]
    fn the_adaptive_starter_repeats_its_posts_and_ends_at_its_length() {
        use super::super::eval::evaluate;
        use crate::expr::{Evaluated, Stored};
        let definition = Definition::from_text(super::adaptive()).expect("reads");
        assert_eq!(definition.to_text().unwrap(), super::adaptive());
        for (length, posts) in [(1.0, 2), (3.0, 3), (7.0, 6)] {
            let instance = [(
                "Length".to_owned(),
                Stored::Literal(Evaluated::Number(length)),
            )]
            .into();
            let inputs = Inputs {
                type_name: Some("1200"),
                instance: &instance,
                variables: NOTHING.variables,
                children: NOTHING.children,
            };
            let made = evaluate(&definition, &inputs).expect("evaluates");
            assert_eq!(made.solids.len(), posts + 2);
            assert!((made.size[0] - length).abs() < 1e-6, "{:?}", made.size);
        }
    }

    #[test]
    fn a_taper_and_a_turned_outline_have_their_volumes() {
        use super::super::eval::evaluate;
        let mut text = starter(super::Category::GenericModel).unwrap().to_owned();
        let from = text.find("parameter").unwrap();
        text.truncate(from);
        text.push_str(concat!(
            "profile key=half axis=y\n",
            "vertex du=0 dv=0\nvertex du=0 dv=1\nvertex du=2 dv=1\nvertex du=2 dv=0\n",
            "profile key=square axis=z\n",
            "vertex du=0 dv=0\nvertex du=2 dv=0\nvertex du=2 dv=2\nvertex du=0 dv=2\n",
            "form key=cone kind=solid profile=square from=origin_z depth=3 material=\"\" subcategory=\"\" taper=0.5\n",
            "form key=drum kind=solid profile=half from=origin_y material=\"\" subcategory=\"\" turned=true\n",
        ));
        let definition = Definition::from_text(&text).expect("reads");
        assert_eq!(definition.to_text().unwrap(), text);
        definition.validate().expect("valid");
        let made = evaluate(&definition, &NOTHING).expect("evaluates");
        let volume = |key: &str| {
            let solid = made.solids.iter().find(|s| s.form == key).unwrap();
            solid.solid.volume()
        };
        // A frustum: h / 3 (A + a + sqrt(A a)); a 48-sided drum of radius 1 and height 2.
        assert!((volume("cone") - (4.0 + 1.0 + 2.0)).abs() < 1e-6);
        let sides = 48.0_f64;
        let drum = sides / 2.0 * (std::f64::consts::TAU / sides).sin() * 2.0;
        assert!((volume("drum") - drum).abs() < 1e-6, "{}", volume("drum"));
    }
}
