//! Who answers a sentence: the connected model, the design of a new building without a model, or
//! an edit without a model.

use archbuilder_assist::agent::offline::asks_for_an_edit;
use archbuilder_assist::agent::sentence::{names_a_building, read};

/// Where a sentence goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Model,
    Design,
    Edit,
}

/// Words that ask for a building to be made, in an empty document.
const DESIGN_WORDS: &[&str] = &["design", "tasarla"];

/// The words of the text in lower case, the Turkish capital İ as i.
fn words(text: &str) -> Vec<String> {
    text.replace('İ', "i")
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether a word of the list starts a word: Turkish adds its endings to the stem.
fn any(words: &[String], list: &[&str]) -> bool {
    words.iter().any(|w| {
        list.iter()
            .any(|l| w == l || ((!l.is_ascii() || *l == "tasarla") && w.starts_with(l)))
    })
}

/// Whether a sentence in a document that has a building clearly asks for another, new one.
fn new_building(text: &str, language: &str) -> bool {
    if !names_a_building(text) {
        return false;
    }
    let words = words(text);
    if any(&words, DESIGN_WORDS) {
        return true;
    }
    if asks_for_an_edit(text) {
        return false;
    }
    let brief = read(text, language).brief;
    words.iter().any(|w| w == "new" || w == "yeni")
        || brief.storeys.is_some()
        || brief.units.is_some()
}

/// Where `text` goes, in a document with or without a building, with or without a model.
pub fn route(text: &str, language: &str, has_building: bool, connected: bool) -> Route {
    if connected {
        return Route::Model;
    }
    let design = if has_building {
        new_building(text, language)
    } else {
        names_a_building(text)
            || any(&words(text), DESIGN_WORDS)
            || !read(text, language).understood.is_empty()
    };
    if design { Route::Design } else { Route::Edit }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_go_where_they_belong() {
        let offline = |text, has| route(text, "en", has, false);
        assert_eq!(offline("a family house", false), Route::Design);
        assert_eq!(offline("5 katlı 20 daireli apartman", false), Route::Design);
        assert_eq!(offline("hello there", false), Route::Edit);
        for edit in [
            "Add a storey like the top one",
            "Make the windows on the south side wider",
            "Evin güney pencerelerini genişlet",
            "Apartmana bir kat ekle",
            "Move the door of the house 50 cm",
            "Which rooms are smaller than the rules ask?",
            "Binayı 5 katlı yap",
            "Zemin kattaki daireleri dükkan yap",
            "turn the flats on the ground floor into shops",
            "Daire 2",
        ] {
            assert_eq!(offline(edit, true), Route::Edit, "{edit}");
        }
        for new in [
            "Design a primary school",
            "Yanına bir okul tasarla",
            "a new house",
            "5 katlı bir apartman yap",
            "4 storey apartment with 16 flats",
            "altı dükkan olan 5 katlı apartman",
        ] {
            assert_eq!(offline(new, true), Route::Design, "{new}");
        }
        assert_eq!(route("a new house", "en", true, true), Route::Model);
    }
}
