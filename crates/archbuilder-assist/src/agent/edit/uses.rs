//! The use of a room by its name, in English and Turkish.

use archbuilder_model::names::fold;

use crate::plan::Use;

/// The words of a name that tell the use; the first line with a word in the name counts.
const WORDS: &[(Use, &[&str])] = &[
    (
        Use::Bath,
        &[
            "bathroom",
            "banyo",
            "en suite",
            "ensuite",
            "shower room",
            "duş",
        ],
    ),
    (
        Use::Wc,
        &["wc", "toilet", "tuvalet", "lavabo", "powder room"],
    ),
    (
        Use::GuestRoom,
        &["guest room", "misafir odası", "hotel room", "otel odası"],
    ),
    (
        Use::Bedroom,
        &[
            "bedroom", "yatak", "nursery", "child", "çocuk", "kids", "ebeveyn", "master",
        ],
    ),
    (Use::Kitchen, &["kitchen", "mutfak"]),
    (Use::OpenOffice, &["open office", "open-plan", "açık ofis"]),
    (
        Use::MultiPurpose,
        &["multi-purpose", "çok amaçlı", "canteen", "yemekhane"],
    ),
    (Use::Meeting, &["meeting", "toplantı", "conference"]),
    (
        Use::Living,
        &[
            "living",
            "salon",
            "oturma",
            "dining",
            "yemek",
            "sitting",
            "family room",
            "aile odası",
        ],
    ),
    (
        Use::Office,
        &[
            "office",
            "ofis",
            "study",
            "çalışma",
            "müdür",
            "öğretmenler",
            "büro",
        ],
    ),
    (
        Use::Classroom,
        &["classroom", "derslik", "sınıf", "workshop"],
    ),
    (Use::Laboratory, &["laborator", "laboratuvar"]),
    (Use::Library, &["library", "kütüphane"]),
    // Where people are examined or treated: a couch, a basin, a cabinet.
    (
        Use::Consulting,
        &[
            "consulting",
            "examination",
            "muayene",
            "treatment",
            "tedavi",
            "pansuman",
            "müdahale",
            "enjeksiyon",
            "vaccination",
            "aşı odası",
            "emergency room",
            "infirmary",
            "revir",
            "doctor",
            "doktor",
        ],
    ),
    (Use::Waiting, &["waiting", "bekleme"]),
    (Use::Archive, &["archive", "arşiv"]),
    (
        Use::Storage,
        &[
            "storage", "store", "depo", "kiler", "closet", "pantry", "giyinme",
        ],
    ),
    (
        Use::Technical,
        &["technical", "teknik", "plant room", "laundry", "çamaşır"],
    ),
    (Use::Shop, &["shop", "dükkan", "mağaza"]),
    (Use::Services, &["services", "tesisat"]),
    (Use::Stair, &["stair", "merdiven"]),
    (Use::Elevator, &["elevator", "asansör"]),
    (
        Use::Lobby,
        &["lobby", "lobi", "entrance hall", "giriş holü"],
    ),
    (Use::Corridor, &["corridor", "koridor"]),
    (
        Use::Hall,
        &["hall", "hol", "antre", "entrance", "giriş", "foyer"],
    ),
];

/// The uses names tell.
pub(in crate::agent) fn all() -> impl Iterator<Item = Use> {
    WORDS.iter().map(|(u, _)| *u)
}

/// The use a room's name tells.
pub(in crate::agent) fn of_name(name: &str) -> Option<Use> {
    let name = fold(name);
    WORDS
        .iter()
        .find(|(_, words)| words.iter().any(|w| name.contains(&fold(w))))
        .map(|(u, _)| *u)
}

/// The name of a room of this use.
pub(in crate::agent) fn name(use_: Use, turkish: bool) -> &'static str {
    let (english, other) = match use_ {
        Use::Living => ("Living room", "Salon"),
        Use::Kitchen => ("Kitchen", "Mutfak"),
        Use::Bedroom => ("Bedroom", "Yatak odası"),
        Use::Bath => ("Bathroom", "Banyo"),
        Use::Wc => ("WC", "WC"),
        Use::Hall => ("Hall", "Hol"),
        Use::Corridor => ("Corridor", "Koridor"),
        Use::Stair => ("Stair", "Merdiven"),
        Use::Elevator => ("Elevator", "Asansör"),
        Use::Services => ("Services", "Tesisat"),
        Use::FireLobby => ("Fire lobby", "Yangın güvenlik holü"),
        Use::AirShaft => ("Pressurization shaft", "Basınçlandırma şaftı"),
        Use::Storage => ("Storage", "Depo"),
        Use::Lobby => ("Entrance hall", "Giriş holü"),
        Use::Office => ("Office", "Ofis"),
        Use::OpenOffice => ("Open office", "Açık ofis"),
        Use::Meeting => ("Meeting room", "Toplantı odası"),
        Use::Classroom => ("Classroom", "Derslik"),
        Use::Laboratory => ("Laboratory", "Laboratuvar"),
        Use::Library => ("Library", "Kütüphane"),
        Use::MultiPurpose => ("Multi-purpose hall", "Çok amaçlı salon"),
        Use::Consulting => ("Consulting room", "Muayene odası"),
        Use::Waiting => ("Waiting area", "Bekleme alanı"),
        Use::GuestRoom => ("Guest room", "Misafir odası"),
        Use::Archive => ("Archive", "Arşiv"),
        Use::Technical => ("Technical room", "Teknik oda"),
        Use::Shop => ("Shop", "Dükkan"),
    };
    if turkish { other } else { english }
}

/// The part of the rule keys `room.<key>.min_area` and `.min_width`.
pub(in crate::agent) fn rule_key(use_: Use) -> Option<&'static str> {
    Some(match use_ {
        Use::Living => "living",
        Use::Bedroom => "bedroom",
        Use::Kitchen => "kitchen",
        Use::Bath => "bath",
        Use::Wc => "wc",
        Use::Office => "office",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_tells_the_use() {
        for (text, use_) in [
            ("Ebeveyn banyosu", Use::Bath),
            ("Ebeveyn yatak odası", Use::Bedroom),
            ("Çocuk odası", Use::Bedroom),
            ("MUTFAK", Use::Kitchen),
            ("Study", Use::Office),
            ("Entrance hall", Use::Lobby),
            ("Hol", Use::Hall),
            ("Multi-purpose hall", Use::MultiPurpose),
        ] {
            assert_eq!(of_name(text), Some(use_), "{text}");
        }
        assert_eq!(of_name("X"), None);
    }

    #[test]
    fn the_name_of_a_use_tells_that_use() {
        for (use_, _) in WORDS {
            for turkish in [false, true] {
                assert_eq!(of_name(name(*use_, turkish)), Some(*use_), "{use_:?}");
            }
        }
    }
}
