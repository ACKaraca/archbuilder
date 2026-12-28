//! The detail library: details kept outside of any project, each a file of [`Item`]s, and a few
//! construction details to start from, drawn here at true size.

use serde::{Deserialize, Serialize};

use crate::annotation::Kind;
use crate::detail_set::{Item, MAX_ITEMS};

/// The longest file of a detail, in bytes.
pub const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// The longest name of a detail, in characters.
pub const MAX_NAME: usize = 100;

/// A detail of the library.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detail {
    /// The name.
    pub name: String,
    /// What it draws; the lower left of its points is the origin.
    pub items: Vec<Item>,
}

impl Detail {
    /// Reads the text of a file; `None` for one that is no detail.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let detail: Self = serde_json::from_str(text).ok()?;
        let sound = !detail.items.is_empty()
            && detail.items.len() <= MAX_ITEMS
            && !detail.name.trim().is_empty()
            && detail.name.chars().count() <= MAX_NAME
            && detail
                .items
                .iter()
                .all(|i| i.annotation([0.0; 2]).is_some());
        sound.then_some(detail)
    }

    /// The text of its file.
    #[must_use]
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Draws a detail in one language.
struct Pencil {
    turkish: bool,
    items: Vec<Item>,
}

impl Pencil {
    fn item(&mut self, kind: Kind, points: &[[f64; 2]], text: Option<&str>, offset: f64) {
        self.items.push(Item {
            kind: kind.name().to_owned(),
            points: points.to_vec(),
            text: text.map(str::to_owned),
            offset,
            ..Item::default()
        });
    }

    /// A box of `pattern` from its lower left with a width and height.
    fn area(&mut self, pattern: &str, [x, y]: [f64; 2], [w, h]: [f64; 2]) {
        let ring = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
        self.item(Kind::Region, &ring, Some(pattern), 0.0);
    }

    fn line(&mut self, points: &[[f64; 2]], weight: f64) {
        self.item(Kind::Line, points, None, weight);
    }

    /// A thin sheet, drawn dashed.
    fn sheet(&mut self, points: &[[f64; 2]]) {
        self.item(Kind::Line, points, Some(crate::detail_set::DASHED), 0.5);
    }

    fn insulation(&mut self, from: [f64; 2], to: [f64; 2], width: f64) {
        self.item(Kind::Insulation, &[from, to], None, width);
    }

    fn component(&mut self, shape: &str, at: [f64; 2], size: f64) {
        self.item(Kind::Component, &[at], Some(shape), size);
    }

    fn cut(&mut self, from: [f64; 2], to: [f64; 2]) {
        self.item(Kind::BreakLine, &[from, to], None, 0.0);
    }

    /// Notes in a column at `x` from `top` down, each with a leader to its point.
    fn notes(&mut self, [x, top]: [f64; 2], notes: &[([f64; 2], &str, &str)]) {
        for (k, (tip, english, turkish)) in notes.iter().enumerate() {
            self.items.push(Item {
                kind: Kind::Text.name().to_owned(),
                points: vec![*tip],
                text: Some((if self.turkish { *turkish } else { *english }).to_owned()),
                position: Some([x, top - 0.08 * k as f64]),
                leader: true,
                ..Item::default()
            });
        }
    }
}

/// A detail to start from: its names in English and Turkish, and what draws it.
type Ready = (&'static str, &'static str, fn(&mut Pencil));

const READY: [Ready; 6] = [
    ("Strip foundation", "Sürekli temel", foundation),
    (
        "Floor slab at an outer wall",
        "Dış duvarda döşeme",
        floor_edge,
    ),
    ("Window sill", "Pencere denizliği", sill),
    ("Flat roof parapet", "Teras çatı parapeti", parapet),
    ("Eaves with a gutter", "Oluklu saçak", eaves),
    ("Wet room threshold", "Islak hacim eşiği", threshold),
];

/// The details every library starts with, with names and notes in the interface `language`.
#[must_use]
pub fn ready(language: &str) -> Vec<Detail> {
    let turkish = language.starts_with("tr");
    READY
        .iter()
        .map(|(english, translated, draw)| {
            let mut pencil = Pencil {
                turkish,
                items: Vec::new(),
            };
            draw(&mut pencil);
            Detail {
                name: (if turkish { *translated } else { *english }).to_owned(),
                items: pencil.items,
            }
        })
        .collect()
}

fn foundation(p: &mut Pencil) {
    p.area("cross", [0.0, 0.0], [1.0, 0.05]);
    p.area("diagonal", [0.1, 0.05], [0.8, 0.4]);
    p.area("diagonal", [0.375, 0.45], [0.25, 0.75]);
    p.sheet(&[[0.355, 0.45], [0.355, 1.2]]);
    p.insulation([0.32, 0.45], [0.32, 1.2], 0.05);
    p.area("diagonal", [0.625, 1.05], [0.775, 0.15]);
    p.area("cross", [0.625, 1.0], [0.775, 0.05]);
    p.line(&[[-0.2, 1.1], [0.295, 1.1]], 0.35);
    p.component("round_tube", [0.0, 0.2], 0.1);
    for x in [0.18, 0.5, 0.82] {
        p.component("rebar", [x, 0.1], 0.016);
    }
    p.cut([0.25, 1.2], [0.75, 1.2]);
    p.cut([1.4, 0.95], [1.4, 1.25]);
    p.notes(
        [1.6, 1.3],
        &[
            ([1.0, 1.12], "Ground slab", "Zemin döşemesi"),
            ([0.9, 1.02], "Blinding", "Grobeton"),
            ([0.5, 0.8], "Foundation wall", "Temel duvarı"),
            ([0.355, 0.7], "Waterproofing", "Su yalıtımı"),
            ([0.32, 0.6], "Insulation 50 mm", "Isı yalıtımı 50 mm"),
            ([0.7, 0.3], "Strip foundation", "Sürekli temel"),
            ([0.05, 0.2], "Drain Ø100", "Drenaj borusu Ø100"),
        ],
    );
}

fn floor_edge(p: &mut Pencil) {
    p.area("cross", [0.1, 0.0], [0.2, 0.5]);
    p.area("diagonal", [0.1, 0.5], [1.1, 0.15]);
    p.area("cross", [0.1, 0.65], [0.2, 0.55]);
    p.insulation([0.05, 0.0], [0.05, 1.2], 0.1);
    p.line(&[[-0.02, 0.0], [-0.02, 1.2]], 0.35);
    p.insulation([0.32, 0.665], [1.2, 0.665], 0.03);
    p.area("none", [0.32, 0.68], [0.88, 0.05]);
    p.area("solid", [0.32, 0.73], [0.88, 0.012]);
    p.line(&[[0.31, 0.0], [0.31, 0.485], [1.2, 0.485]], 0.25);
    p.cut([-0.1, 1.2], [0.4, 1.2]);
    p.cut([-0.1, 0.0], [0.4, 0.0]);
    p.cut([1.2, 0.42], [1.2, 0.8]);
    p.notes(
        [1.4, 1.1],
        &[
            ([0.2, 1.0], "Masonry 200 mm", "Tuğla duvar 200 mm"),
            ([0.05, 0.9], "Insulation 100 mm", "Isı yalıtımı 100 mm"),
            ([-0.02, 0.85], "Render", "Dış sıva"),
            ([0.8, 0.736], "Floor finish", "Döşeme kaplaması"),
            ([0.9, 0.7], "Screed 50 mm", "Şap 50 mm"),
            (
                [1.0, 0.665],
                "Impact sound insulation",
                "Darbe sesi yalıtımı",
            ),
            (
                [1.0, 0.57],
                "Concrete slab 150 mm",
                "Betonarme döşeme 150 mm",
            ),
        ],
    );
}

fn sill(p: &mut Pencil) {
    p.area("cross", [0.1, 0.0], [0.2, 0.5]);
    p.insulation([0.05, 0.0], [0.05, 0.5], 0.1);
    p.line(&[[-0.02, 0.0], [-0.02, 0.5]], 0.35);
    // The outer sill falls away from the window.
    p.item(
        Kind::Region,
        &[[-0.07, 0.5], [0.13, 0.53], [0.13, 0.55], [-0.07, 0.52]],
        Some("solid"),
        0.0,
    );
    p.area("solid", [0.21, 0.5], [0.16, 0.03]);
    p.area("diagonal", [0.13, 0.5], [0.08, 0.09]);
    p.area("none", [0.135, 0.59], [0.07, 0.08]);
    p.area("none", [0.155, 0.64], [0.028, 0.36]);
    p.line(&[[0.169, 0.67], [0.169, 1.0]], 0.18);
    p.sheet(&[[0.1, 0.495], [0.3, 0.495]]);
    p.cut([-0.1, 0.0], [0.4, 0.0]);
    p.cut([0.08, 1.0], [0.26, 1.0]);
    p.notes(
        [0.6, 0.95],
        &[
            ([0.17, 0.85], "Double glazing", "Çift cam"),
            ([0.17, 0.62], "Sash", "Kanat"),
            ([0.17, 0.55], "Frame", "Kasa"),
            ([0.33, 0.515], "Inner sill", "İç denizlik"),
            (
                [0.0, 0.52],
                "Outer sill, 5 % fall",
                "Dış denizlik, % 5 eğim",
            ),
            ([0.25, 0.495], "Sealing sheet", "Yalıtım bandı"),
            ([0.2, 0.2], "Masonry", "Tuğla duvar"),
        ],
    );
}

fn parapet(p: &mut Pencil) {
    p.area("diagonal", [0.0, 0.0], [1.4, 0.15]);
    p.area("diagonal", [0.0, 0.15], [0.2, 0.55]);
    p.item(
        Kind::Region,
        &[[0.2, 0.15], [1.4, 0.15], [1.4, 0.17], [0.2, 0.2]],
        Some("cross"),
        0.0,
    );
    p.insulation([0.28, 0.255], [1.4, 0.235], 0.12);
    p.insulation([0.23, 0.2], [0.23, 0.6], 0.05);
    p.sheet(&[[1.4, 0.305], [0.27, 0.325], [0.27, 0.68], [0.0, 0.7]]);
    p.area("cross", [0.32, 0.33], [1.08, 0.05]);
    p.item(
        Kind::Region,
        &[[-0.05, 0.72], [0.3, 0.7], [0.3, 0.73], [-0.05, 0.75]],
        Some("solid"),
        0.0,
    );
    p.line(&[[-0.05, 0.72], [-0.05, 0.66]], 0.35);
    p.line(&[[0.3, 0.7], [0.3, 0.64]], 0.35);
    p.cut([1.4, -0.05], [1.4, 0.42]);
    p.notes(
        [1.6, 0.85],
        &[
            ([0.2, 0.72], "Metal coping", "Metal harpuşta"),
            ([0.8, 0.36], "Gravel 50 mm", "Çakıl 50 mm"),
            ([0.9, 0.314], "Roof membrane", "Su yalıtım membranı"),
            ([1.0, 0.24], "Insulation 120 mm", "Isı yalıtımı 120 mm"),
            ([1.1, 0.17], "Screed to fall", "Eğim betonu"),
            ([1.2, 0.07], "Concrete slab", "Betonarme döşeme"),
        ],
    );
}

fn eaves(p: &mut Pencil) {
    // Along the rafter with a slope of 1 to 2.
    let on = |x: f64, up: f64| [x, 0.5 * x + up];
    p.area("cross", [0.5, -0.35], [0.2, 0.45]);
    p.component("timber", [0.6, 0.15], 0.1);
    let band = |p: &mut Pencil, pattern: &str, low: f64, high: f64| {
        let ring = [on(0.0, low), on(1.4, low), on(1.4, high), on(0.0, high)];
        p.item(Kind::Region, &ring, Some(pattern), 0.0);
    };
    band(p, "none", -0.1, 0.08);
    p.insulation(on(0.75, -0.01), on(1.4, -0.01), 0.15);
    band(p, "solid", 0.08, 0.1);
    p.sheet(&[on(-0.03, 0.115), on(1.4, 0.115)]);
    p.line(&[on(-0.06, 0.16), on(1.4, 0.16)], 0.5);
    p.line(&[on(-0.06, 0.185), on(1.4, 0.185)], 0.35);
    p.area("none", [-0.025, -0.12], [0.025, 0.22]);
    p.component("gutter", [-0.095, 0.03], 0.12);
    p.line(&[[0.0, -0.1], [0.5, 0.0]], 0.25);
    p.cut([0.4, -0.35], [0.8, -0.35]);
    p.notes(
        [1.6, 0.9],
        &[
            (
                on(1.1, 0.17),
                "Roof tiles on battens",
                "Çıta üzerine kiremit",
            ),
            (on(1.0, 0.115), "Underlay", "Su yalıtım örtüsü"),
            (on(1.05, 0.09), "Boarding", "Kaplama tahtası"),
            (
                on(1.0, -0.01),
                "Insulation between rafters",
                "Mertek arası ısı yalıtımı",
            ),
            (on(0.9, -0.08), "Rafter", "Mertek"),
            ([0.6, 0.15], "Wall plate", "Duvar yastığı"),
            ([-0.095, 0.03], "Gutter", "Yağmur oluğu"),
        ],
    );
}

fn threshold(p: &mut Pencil) {
    p.area("diagonal", [0.0, 0.0], [1.6, 0.15]);
    p.area("none", [0.0, 0.15], [0.78, 0.045]);
    p.area("none", [0.82, 0.15], [0.78, 0.065]);
    p.area("solid", [0.0, 0.2], [0.78, 0.01]);
    p.area("solid", [0.82, 0.215], [0.78, 0.015]);
    p.area("cross", [0.78, 0.15], [0.04, 0.09]);
    p.sheet(&[[0.0, 0.1975], [0.775, 0.1975], [0.775, 0.24]]);
    p.line(&[[0.78, 0.24], [0.78, 0.9]], 0.18);
    p.line(&[[0.82, 0.24], [0.82, 0.9]], 0.18);
    p.cut([0.0, -0.05], [0.0, 0.3]);
    p.cut([1.6, -0.05], [1.6, 0.3]);
    p.cut([0.7, 0.9], [0.9, 0.9]);
    p.notes(
        [1.8, 0.7],
        &[
            ([0.8, 0.6], "Door leaf", "Kapı kanadı"),
            ([0.8, 0.22], "Threshold", "Eşik"),
            ([1.2, 0.222], "Floor finish", "Döşeme kaplaması"),
            ([0.4, 0.205], "Tiles in adhesive", "Seramik kaplama"),
            ([0.5, 0.1975], "Tanking", "Su yalıtımı"),
            ([1.2, 0.18], "Screed", "Şap"),
            ([1.2, 0.07], "Concrete slab", "Betonarme döşeme"),
        ],
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    #[test]
    fn the_ready_details_can_be_placed_and_kept_in_both_languages() {
        for language in ["en-US", "tr-TR"] {
            for detail in ready(language) {
                assert_eq!(Detail::parse(&detail.to_text()).unwrap(), detail);
            }
        }
        assert!(Detail::parse("{\"name\":\"a\",\"items\":[]}").is_none());
    }
}
