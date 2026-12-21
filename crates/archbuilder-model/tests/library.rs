//! Every family of the starter library evaluates at its default, least and greatest sizes and in
//! each of its types, in both languages.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::collections::{BTreeMap, BTreeSet};

use archbuilder_model::expr::{Evaluated, Stored};
use archbuilder_model::family::library::{self, FAMILIES, GROUPS};

#[test]
fn every_family_evaluates_at_its_limits_and_in_its_types() {
    let mut ids = BTreeSet::new();
    for (key, group, en, tr) in FAMILIES {
        assert!(GROUPS.contains(&group), "{key}");
        assert!(ids.insert(library::family_id(key)), "{key}");
        for turkish in [false, true] {
            let published = library::published(key, turkish)
                .unwrap_or_else(|e| panic!("{key}: {e:?}"))
                .unwrap();
            assert_eq!(published.name, if turkish { tr } else { en });
        }
        let d = library::definition(key, false).unwrap().unwrap();
        for t in &d.types {
            let made = d
                .evaluate_with(Some(&t.name), &BTreeMap::new())
                .unwrap_or_else(|e| panic!("{key} {}: {e:?}", t.name));
            assert!(made.volume > 0.0, "{key}");
        }
        for limit in [0, 1] {
            let set = d
                .parameters
                .iter()
                .map(|p| {
                    let at = if limit == 0 { p.minimum } else { p.maximum };
                    let value = Stored::Literal(Evaluated::Number(at.unwrap()));
                    (p.key.clone(), value)
                })
                .collect();
            let made = d
                .evaluate_with(None, &set)
                .unwrap_or_else(|e| panic!("{key} at limit {limit}: {e:?}"));
            assert!(made.volume > 0.0, "{key}");
            // The body fills the width and depth it names; handles and basins may differ a little.
            for (at, name) in ["Width", "Depth"].into_iter().enumerate() {
                let Some(Evaluated::Number(named)) = made.values.get(name) else {
                    continue;
                };
                assert!(
                    (made.size[at] - named).abs() < 0.16,
                    "{key} at limit {limit}: {name} {named} but {}",
                    made.size[at]
                );
            }
        }
    }
    assert!(library::definition("nothing", false).unwrap().is_none());
}
