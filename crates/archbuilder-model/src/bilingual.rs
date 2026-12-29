//! Sheets in a second language.
//!
//! The project keeps the second language, whether it stands beside the first or in its place, and
//! the person's own translations. Everything that is written on a sheet is looked up here: first in
//! those, then, between English and Turkish, in a list of the words of building drawings. A text of
//! which one word is not known has no translation and stays as it is.

use std::collections::{BTreeMap, HashMap};

use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::family::library;
use crate::types::project;
use crate::{defaults, sheet_layout, spatial, types};

/// The most bytes the project keeps.
pub const MAX_BYTES: u64 = 1 << 20;
/// The most characters of a text or its translation.
pub const MAX_CHARS: usize = 4000;
/// The most words of a term of the list.
const LONGEST: usize = 4;

/// What the project keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Second {
    /// The second language, such as `en`; empty for none.
    pub language: String,
    /// Whether it stands in the place of the first instead of beside it.
    pub alone: bool,
    /// The person's own translations, by the text as it is written in the project.
    pub words: BTreeMap<String, String>,
}

impl Second {
    /// That of the project; none by default.
    #[must_use]
    pub fn of(snapshot: &Snapshot) -> Self {
        spatial::project(snapshot)
            .and_then(|p| {
                serde_json::from_str(types::text(&p.values, project::SECOND_LANGUAGE)?).ok()
            })
            .unwrap_or_default()
    }

    /// Whether the texts can be kept.
    #[must_use]
    pub fn valid(&self) -> bool {
        let language = self.language.len() <= 16
            && self
                .language
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-');
        language
            && self.words.iter().flat_map(|(a, b)| [a, b]).all(|t| {
                !t.trim().is_empty()
                    && t.chars().count() <= MAX_CHARS
                    && t.chars().all(|c| c == '\n' || !c.is_control())
            })
    }
}

/// Looks texts up in the second language.
#[derive(Debug, Clone, Default)]
pub struct Words {
    own: HashMap<String, String>,
    terms: HashMap<String, &'static str>,
    /// Whether the first and the second language are Turkish.
    turkish: [bool; 2],
    /// Whether the second language stands in the place of the first.
    pub alone: bool,
}

impl Words {
    /// The words from `language`, that of the sheets, into the second language of the project;
    /// `None` without one.
    #[must_use]
    pub fn of(snapshot: &Snapshot, language: &str) -> Option<Self> {
        Self::new(&Second::of(snapshot), language)
    }

    /// The words of `second` from `language`.
    #[must_use]
    pub fn new(second: &Second, language: &str) -> Option<Self> {
        let same = |a: &str, b: &str| {
            a.get(..2)
                .zip(b.get(..2))
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        };
        if second.language.is_empty() || same(&second.language, language) {
            return None;
        }
        let turkish = [language, &second.language].map(defaults::turkish);
        // The list is between Turkish and English; the sheets are in one of them.
        let known = turkish[0] || same(&second.language, "tr");
        let known = known && (turkish[1] || same(&second.language, "en"));
        let mut terms = HashMap::new();
        if known {
            let headers = sheet_layout::HEADERS.iter().map(|(_, en, tr)| (*en, *tr));
            let families = library::FAMILIES.iter().map(|(_, _, en, tr)| (*en, *tr));
            for (en, tr) in TERMS.iter().copied().chain(headers).chain(families) {
                let (from, to) = if turkish[0] { (tr, en) } else { (en, tr) };
                terms.entry(fold(from, turkish[0])).or_insert(to);
            }
        }
        Some(Self {
            own: second
                .words
                .iter()
                .map(|(a, b)| (fold(a, turkish[0]), b.clone()))
                .collect(),
            terms,
            turkish,
            alone: second.alone,
        })
    }

    /// Adds the translation `to` of `from`, unless the person gave one.
    pub fn add(&mut self, from: &str, to: &str) {
        if from != to && from.chars().any(char::is_alphabetic) {
            self.own
                .entry(fold(from, self.turkish[0]))
                .or_insert_with(|| to.to_owned());
        }
    }

    /// What the person wrote for the whole of `text`.
    #[must_use]
    pub fn written(&self, text: &str) -> Option<String> {
        self.own.get(&fold(text, self.turkish[0])).cloned()
    }

    /// `text` in the second language; `None` when it is not known or reads the same.
    #[must_use]
    pub fn get(&self, text: &str) -> Option<String> {
        let text = text.trim();
        if !text.chars().any(char::is_alphabetic) {
            return None;
        }
        let found = match self.own.get(&fold(text, self.turkish[0])) {
            Some(own) => own.clone(),
            None => self.composed(text)?,
        };
        (found != text).then_some(found)
    }

    /// `text` put together from terms; numbers and signs between them stay.
    fn composed(&self, text: &str) -> Option<String> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut out: Vec<String> = Vec::new();
        let (mut at, mut found) = (0, false);
        while at < words.len() {
            if let Some((storey, used)) = self.storey(&words[at..]) {
                out.push(storey);
                at += used;
                found = true;
                continue;
            }
            let longest = LONGEST.min(words.len() - at);
            let term = (1..=longest).rev().find_map(|n| {
                let joined = words[at..at + n].join(" ");
                let bare = joined.trim_matches(is_sign);
                let to = match self.own.get(&fold(bare, self.turkish[0])) {
                    Some(own) => own.as_str(),
                    None => self.terms.get(&fold(bare, self.turkish[0]))?,
                };
                // The signs around the term stay where they are.
                Some((n, joined.replacen(bare, &self.like(bare, to), 1)))
            });
            if let Some((n, term)) = term {
                out.push(term);
                at += n;
                found = true;
            } else if is_code(words[at]) {
                out.push(words[at].to_owned());
                at += 1;
            } else {
                return None;
            }
        }
        found.then(|| out.join(" "))
    }

    /// The numbered storey at the start of `words` and the words it takes: `2. kat`, `Floor 2`.
    fn storey(&self, words: &[&str]) -> Option<(String, usize)> {
        let [a, b, ..] = words else { return None };
        let number = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
        if self.turkish == [true, false] {
            let n = a.strip_suffix('.').filter(|n| number(n))?;
            let kat = fold(b.trim_matches(is_sign), true);
            (kat == "kat" || kat == "katı").then(|| (format!("Floor {n}"), 2))
        } else if self.turkish == [false, true] {
            let floor = ["floor", "level", "storey"].contains(&fold(a, false).as_str());
            (floor && number(b)).then(|| (format!("{b}. Kat"), 2))
        } else {
            None
        }
    }

    /// `to` with the letters as large as those of `from`.
    fn like(&self, from: &str, to: &str) -> String {
        let letters = || from.chars().filter(|c| c.is_alphabetic());
        if letters().count() > 1 && letters().all(char::is_uppercase) {
            return to.chars().map(|c| self.upper(c)).collect();
        }
        let mut chars = to.chars();
        match (letters().next(), chars.next()) {
            (Some(l), Some(first)) if l.is_uppercase() => self.upper(first) + chars.as_str(),
            (Some(_), Some(first)) if to.chars().filter(|c| c.is_uppercase()).count() < 2 => {
                first.to_lowercase().chain(chars).collect()
            }
            _ => to.to_owned(),
        }
    }

    fn upper(&self, c: char) -> String {
        if c == 'i' && self.turkish[1] {
            "İ".to_owned()
        } else {
            c.to_uppercase().collect()
        }
    }
}

/// `text` in small letters, with single spaces.
fn fold(text: &str, turkish: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        for c in word.chars() {
            match c {
                'I' if turkish => out.push('ı'),
                'İ' => out.push('i'),
                c => out.extend(c.to_lowercase()),
            }
        }
    }
    out
}

fn is_sign(c: char) -> bool {
    matches!(
        c,
        '(' | ')' | '[' | ']' | ',' | ';' | ':' | '.' | '"' | '/' | '-' | '–'
    )
}

/// Whether something in `text` reads differently in another language.
#[must_use]
pub fn has_words(text: &str) -> bool {
    text.split_whitespace().any(|w| !is_code(w))
}

/// Whether a word reads the same in every language: a number, a sign, a unit or a code.
fn is_code(word: &str) -> bool {
    let word = word.trim_matches(is_sign);
    let letters = word.chars().filter(|c| c.is_alphabetic()).count();
    letters == 0
        || word.chars().any(|c| c.is_ascii_digit())
        || matches!(
            word,
            "m" | "cm" | "mm" | "m²" | "m³" | "kg" | "kN" | "kW" | "x"
        )
        || (letters <= 2 && word.chars().all(|c| !c.is_lowercase()))
}

/// The words of building drawings in English and Turkish.
const TERMS: [(&str, &str); 311] = [
    ("Living room", "Salon"),
    ("Living room", "Oturma odası"),
    ("Bedroom", "Yatak odası"),
    ("Main bedroom", "Ebeveyn yatak odası"),
    ("Children's room", "Çocuk odası"),
    ("Guest room", "Misafir odası"),
    ("Room", "Oda"),
    ("Finishes", "Bitişler"),
    ("Equipment", "Donanım"),
    ("Kitchen", "Mutfak"),
    ("Open kitchen", "Açık mutfak"),
    ("Dining room", "Yemek odası"),
    ("Bathroom", "Banyo"),
    ("Main bathroom", "Ebeveyn banyosu"),
    ("Shower", "Duş"),
    ("WC", "WC"),
    ("Toilet", "Tuvalet"),
    ("Toilet men", "Erkek tuvaleti"),
    ("WC men", "Erkek WC"),
    ("WC women", "Kadın WC"),
    ("Toilet women", "Kadın tuvaleti"),
    ("Accessible WC", "Engelli WC"),
    ("Entrance", "Giriş"),
    ("Entrance hall", "Giriş holü"),
    ("Entrance hall", "Antre"),
    ("Hall", "Hol"),
    ("Corridor", "Koridor"),
    ("Night hall", "Gece holü"),
    ("Balcony", "Balkon"),
    ("Terrace", "Teras"),
    ("Loggia", "Loca"),
    ("Veranda", "Veranda"),
    ("Garden", "Bahçe"),
    ("Garage", "Garaj"),
    ("Parking", "Otopark"),
    ("Storage", "Depo"),
    ("Pantry", "Kiler"),
    ("Dressing room", "Giyinme odası"),
    ("Laundry", "Çamaşır odası"),
    ("Study", "Çalışma odası"),
    ("Office", "Ofis"),
    ("Open office", "Açık ofis"),
    ("Manager's office", "Müdür odası"),
    ("Meeting room", "Toplantı odası"),
    ("Reception", "Danışma"),
    ("Waiting room", "Bekleme salonu"),
    ("Lobby", "Lobi"),
    ("Foyer", "Fuaye"),
    ("Archive", "Arşiv"),
    ("Classroom", "Derslik"),
    ("Laboratory", "Laboratuvar"),
    ("Library", "Kütüphane"),
    ("Canteen", "Kantin"),
    ("Dining hall", "Yemekhane"),
    ("Shop", "Dükkân"),
    ("Shop", "Mağaza"),
    ("Workshop", "Atölye"),
    ("Stairwell", "Merdiven holü"),
    ("Stair", "Merdiven"),
    ("Fire stair", "Yangın merdiveni"),
    ("Lift", "Asansör"),
    ("Elevator", "Asansör"),
    ("Shaft", "Şaft"),
    ("Technical room", "Teknik oda"),
    ("Mechanical room", "Tesisat odası"),
    ("Electrical room", "Elektrik odası"),
    ("Boiler room", "Kazan dairesi"),
    ("Server room", "Sunucu odası"),
    ("Water tank", "Su deposu"),
    ("Shelter", "Sığınak"),
    ("Janitor's room", "Kapıcı dairesi"),
    ("Cleaning room", "Temizlik odası"),
    ("Roof space", "Çatı arası"),
    ("Light well", "Aydınlık"),
    ("Pool", "Havuz"),
    ("Gym", "Spor salonu"),
    ("Ground floor", "Zemin kat"),
    ("Basement", "Bodrum kat"),
    ("Basement", "Bodrum"),
    ("Mezzanine", "Asma kat"),
    ("Attic", "Çatı katı"),
    ("Typical floor", "Normal kat"),
    ("Floor", "Kat"),
    ("Roof", "Çatı"),
    ("Plan", "Planı"),
    ("Plan", "Plan"),
    ("Floor plan", "Kat planı"),
    ("Ground floor plan", "Zemin kat planı"),
    ("Basement plan", "Bodrum kat planı"),
    ("Typical floor plan", "Normal kat planı"),
    ("Roof plan", "Çatı planı"),
    ("Site plan", "Vaziyet planı"),
    ("Ceiling plan", "Tavan planı"),
    ("Foundation plan", "Temel planı"),
    ("Structural plan", "Kalıp planı"),
    ("Furniture plan", "Tefriş planı"),
    ("Fire safety plan", "Yangın planı"),
    ("Electrical plan", "Elektrik planı"),
    ("Section", "Kesit"),
    ("Section", "Kesiti"),
    ("Sections", "Kesitler"),
    ("Elevation", "Görünüş"),
    ("Elevation", "Görünüşü"),
    ("Elevations", "Görünüşler"),
    ("Facade", "Cephe"),
    ("Facade", "Cephesi"),
    ("Front elevation", "Ön cephe"),
    ("Rear elevation", "Arka cephe"),
    ("Left elevation", "Sol cephe"),
    ("Right elevation", "Sağ cephe"),
    ("North elevation", "Kuzey cephesi"),
    ("South elevation", "Güney cephesi"),
    ("East elevation", "Doğu cephesi"),
    ("West elevation", "Batı cephesi"),
    ("North elevation", "Kuzey görünüşü"),
    ("South elevation", "Güney görünüşü"),
    ("East elevation", "Doğu görünüşü"),
    ("West elevation", "Batı görünüşü"),
    ("Detail", "Detay"),
    ("Detail", "Detayı"),
    ("Details", "Detaylar"),
    ("Perspective", "Perspektif"),
    ("3D view", "3B görünüm"),
    ("3D", "3B"),
    ("Schedule", "Çizelge"),
    ("Schedule", "Çizelgesi"),
    ("Door schedule", "Kapı çizelgesi"),
    ("Window schedule", "Pencere çizelgesi"),
    ("Room schedule", "Mahal listesi"),
    ("Wall schedule", "Duvar çizelgesi"),
    ("Doors", "Kapılar"),
    ("Windows", "Pencereler"),
    ("Rooms", "Mahaller"),
    ("Walls", "Duvarlar"),
    ("Floors", "Döşemeler"),
    ("Columns", "Kolonlar"),
    ("Beams", "Kirişler"),
    ("Stairs", "Merdivenler"),
    ("Materials", "Malzemeler"),
    ("Sheet list", "Pafta listesi"),
    ("Legend", "Lejant"),
    ("Notes", "Notlar"),
    ("General notes", "Genel notlar"),
    ("Keynotes", "Anahtar notlar"),
    ("North", "Kuzey"),
    ("South", "Güney"),
    ("East", "Doğu"),
    ("West", "Batı"),
    ("Front", "Ön"),
    ("Rear", "Arka"),
    ("Left", "Sol"),
    ("Right", "Sağ"),
    ("Interior", "İç"),
    ("Exterior", "Dış"),
    ("Total", "Toplam"),
    ("Subtotal", "Ara toplam"),
    ("Yes", "Evet"),
    ("No", "Hayır"),
    ("None", "Yok"),
    ("Wall", "Duvar"),
    ("Exterior wall", "Dış duvar"),
    ("Interior wall", "İç duvar"),
    ("Partition wall", "Bölme duvar"),
    ("Curtain wall", "Giydirme cephe"),
    ("Retaining wall", "İstinat duvarı"),
    ("Shear wall", "Perde duvar"),
    ("Door", "Kapı"),
    ("Interior door", "İç kapı"),
    ("Exterior door", "Dış kapı"),
    ("Entrance door", "Giriş kapısı"),
    ("Fire door", "Yangın kapısı"),
    ("Double door", "Çift kanatlı kapı"),
    ("Sliding door", "Sürgülü kapı"),
    ("Garage door", "Garaj kapısı"),
    ("Window", "Pencere"),
    ("Slab", "Döşeme"),
    ("Slab", "Döşemesi"),
    ("Ceiling", "Tavan"),
    ("Suspended ceiling", "Asma tavan"),
    ("Column", "Kolon"),
    ("Beam", "Kiriş"),
    ("Foundation", "Temel"),
    ("Foundation", "Temeli"),
    ("Railing", "Korkuluk"),
    ("Handrail", "Küpeşte"),
    ("Ramp", "Rampa"),
    ("Parapet", "Parapet"),
    ("Skylight", "Çatı penceresi"),
    ("Chimney", "Baca"),
    ("Gutter", "Oluk"),
    ("Downpipe", "Yağmur iniş borusu"),
    ("Threshold", "Eşik"),
    ("Sill", "Denizlik"),
    ("Counter", "Tezgâh"),
    ("Sink", "Evye"),
    ("Washbasin", "Lavabo"),
    ("Bathtub", "Küvet"),
    ("Refrigerator", "Buzdolabı"),
    ("Washing machine", "Çamaşır makinesi"),
    ("Dishwasher", "Bulaşık makinesi"),
    ("Concrete", "Beton"),
    ("Reinforced concrete", "Betonarme"),
    ("Lean concrete", "Grobeton"),
    ("Screed", "Şap"),
    ("Brick", "Tuğla"),
    ("Masonry", "Yığma"),
    ("Aerated concrete", "Gazbeton"),
    ("Concrete block", "Beton blok"),
    ("Plaster", "Sıva"),
    ("Interior plaster", "İç sıva"),
    ("Exterior plaster", "Dış sıva"),
    ("Gypsum plaster", "Alçı sıva"),
    ("Gypsum board", "Alçıpan"),
    ("Gypsum board", "Alçı levha"),
    ("Paint", "Boya"),
    ("Water-based paint", "Su bazlı boya"),
    ("Tile", "Fayans"),
    ("Ceramic tile", "Seramik"),
    ("Ceramic floor", "Seramik zemin"),
    ("Porcelain tile", "Porselen seramik"),
    ("Marble", "Mermer"),
    ("Granite", "Granit"),
    ("Natural stone", "Doğal taş"),
    ("Parquet", "Parke"),
    ("Laminate", "Laminat"),
    ("Laminate flooring", "Laminat parke"),
    ("Carpet", "Halı"),
    ("Vinyl", "Vinil"),
    ("Epoxy", "Epoksi"),
    ("Timber", "Ahşap"),
    ("Steel", "Çelik"),
    ("Stainless steel", "Paslanmaz çelik"),
    ("Aluminum", "Alüminyum"),
    ("Aluminium", "Alüminyum"),
    ("Glass", "Cam"),
    ("Double glazing", "Çift cam"),
    ("Triple glazing", "Üçlü cam"),
    ("Laminated glass", "Lamine cam"),
    ("Insulation", "Yalıtım"),
    ("Heat insulation", "Isı yalıtımı"),
    ("Waterproofing", "Su yalıtımı"),
    ("Sound insulation", "Ses yalıtımı"),
    ("Mineral wool", "Taş yünü"),
    ("Rock wool", "Taş yünü"),
    ("Glass wool", "Cam yünü"),
    ("Vapor barrier", "Buhar kesici"),
    ("Air gap", "Hava boşluğu"),
    ("Roof tile", "Kiremit"),
    ("Clay tile", "Kiremit"),
    ("Gravel", "Çakıl"),
    ("Paving", "Parke taşı"),
    ("Asphalt", "Asfalt"),
    ("Soil", "Toprak"),
    ("Lawn", "Çim"),
    ("Sand", "Kum"),
    ("Skirting", "Süpürgelik"),
    ("Floor finish", "Zemin kaplaması"),
    ("Wall finish", "Duvar kaplaması"),
    ("Ceiling finish", "Tavan kaplaması"),
    ("Cladding", "Cephe kaplaması"),
    ("White", "Beyaz"),
    ("Black", "Siyah"),
    ("Gray", "Gri"),
    ("Brown", "Kahverengi"),
    ("Red", "Kırmızı"),
    ("Blue", "Mavi"),
    ("Green", "Yeşil"),
    ("Natural", "Doğal"),
    ("Existing", "Mevcut"),
    ("New construction", "Yeni yapım"),
    ("Demolished", "Yıkılacak"),
    ("Property line", "Parsel sınırı"),
    ("Site", "Arsa"),
    ("Building", "Bina"),
    ("Block", "Blok"),
    ("Apartment", "Daire"),
    ("Villa", "Villa"),
    ("House", "Ev"),
    ("Office building", "Ofis binası"),
    ("Apartment building", "Apartman"),
    ("Residence", "Konut"),
    ("School", "Okul"),
    ("Hospital", "Hastane"),
    ("Hotel", "Otel"),
    ("Architectural project", "Mimari proje"),
    ("Structural project", "Statik proje"),
    ("Preliminary design", "Ön proje"),
    ("Building permit", "Yapı ruhsatı"),
    ("Permit drawings", "Ruhsat projesi"),
    ("Working drawings", "Uygulama projesi"),
    ("Construction drawings", "Uygulama projesi"),
    ("Architect", "Mimar"),
    ("Civil engineer", "İnşaat mühendisi"),
    ("Mechanical engineer", "Makine mühendisi"),
    ("Electrical engineer", "Elektrik mühendisi"),
    ("Drawn by", "Çizen"),
    ("Checked by", "Kontrol eden"),
    ("Approved by", "Onaylayan"),
    ("Revision", "Revizyon"),
    ("First issue", "İlk yayın"),
    ("Not for construction", "Yapım için değildir"),
    ("Area", "Alan"),
    ("Height", "Yükseklik"),
    ("Width", "Genişlik"),
    ("Length", "Uzunluk"),
    ("Thickness", "Kalınlık"),
    ("Net", "Net"),
    ("Gross", "Brüt"),
    ("Net area", "Net alan"),
    ("Gross area", "Brüt alan"),
    ("and", "ve"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn words(from: &str, to: &str) -> Words {
        let second = Second {
            language: to.into(),
            words: BTreeMap::from([("Ali Usta Odası".to_owned(), "Foreman".to_owned())]),
            ..Second::default()
        };
        Words::new(&second, from).unwrap()
    }

    #[test]
    fn a_text_is_put_together_from_the_words_of_drawings() {
        let w = words("tr-TR", "en");
        for (from, to) in [
            ("Salon", "Living room"),
            ("SALON", "LIVING ROOM"),
            ("Yatak Odası 2", "Bedroom 2"),
            ("Zemin Kat Planı", "Ground floor plan"),
            ("2. Kat Planı", "Floor 2 Plan"),
            ("A-A Kesiti", "A-A Section"),
            ("Mutfak (12,5 m²)", "Kitchen (12,5 m²)"),
            ("ali usta odası", "Foreman"),
        ] {
            assert_eq!(w.get(from).as_deref(), Some(to), "{from}");
        }
        for same in ["12,5 m²", "K101", "Bilinmeyen Salon", ""] {
            assert_eq!(w.get(same), None, "{same}");
        }
        let w = words("en", "tr");
        assert_eq!(w.get("Floor 2").as_deref(), Some("2. Kat"));
        assert_eq!(w.get("KITCHEN").as_deref(), Some("MUTFAK"));
        assert_eq!(w.get("INTERIOR DOOR").as_deref(), Some("İÇ KAPI"));
    }

    #[test]
    fn the_same_language_needs_no_words_and_another_one_only_those_given() {
        let second = |language: &str| Second {
            language: language.into(),
            words: BTreeMap::from([("Salon".to_owned(), "Wohnzimmer".to_owned())]),
            ..Second::default()
        };
        assert!(Words::new(&second("tr"), "tr-TR").is_none());
        assert!(Words::new(&second(""), "tr").is_none());
        let german = Words::new(&second("de"), "tr").unwrap();
        assert_eq!(german.get("SALON").as_deref(), Some("Wohnzimmer"));
        assert_eq!(german.get("Mutfak"), None);
    }
}
