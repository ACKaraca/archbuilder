//! How a 3D view is displayed beyond its visual style: edges, smooth lines, the transparency of
//! faces, silhouettes, shadows, fading with depth, light, the white model, lines drawn by hand and
//! the building taken apart.
//!
//! The choices are named settings ([`crate::view_settings`]) of the view, one key each, and only
//! what differs from [`Look::default`] is stored, so a view written before them looks the same. A
//! view template that sets the display stores the style and every choice in its own settings.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value};

use crate::explode::{self, Explode};
use crate::model_view::VisualStyle;
use crate::sun::Setting;
use crate::types::MODEL_VIEW;
use crate::{graphics, model_view, spatial, view_settings};

/// The key of the visual style, set in a view template only: a view has a field for it.
pub const STYLE: &str = "display.style";
/// The key of the edges.
pub const EDGES: &str = "display.edges";
/// The key of the smooth lines.
pub const SMOOTH: &str = "display.smooth";
/// The key of the transparency.
pub const TRANSPARENCY: &str = "display.transparency";
/// The key of the silhouettes.
pub const SILHOUETTES: &str = "display.silhouettes";
/// The key of the cast shadows.
pub const SHADOWS: &str = "display.shadows";
/// The key of the darker corners.
pub const CORNERS: &str = "display.corners";
/// The key of the fading with depth.
pub const FADE: &str = "display.fade";
/// The key of the light of sun and sky.
pub const SUNLIGHT: &str = "display.sunlight";
/// The key of the exposure of the realistic style.
pub const EXPOSURE: &str = "display.exposure";
/// The smallest and the largest exposure, in percent.
pub const EXPOSURE_RANGE: (u16, u16) = (10, 400);
/// The key of the strengths of the light.
pub const STRENGTHS: &str = "display.strengths";
/// The key of the place, date and time of the sun.
pub const SUN: &str = "display.sun";
/// The key of the white model.
pub const WHITE: &str = "display.white";
/// The key of the lines drawn by hand.
pub const HAND: &str = "display.hand";
/// The key of the distances the building is taken apart by.
pub const EXPLODE: &str = "display.explode";
/// The key of the people and trees.
pub const ENTOURAGE: &str = "display.entourage";
/// Every key.
pub const KEYS: [&str; 16] = [
    STYLE,
    EDGES,
    SMOOTH,
    TRANSPARENCY,
    SILHOUETTES,
    SHADOWS,
    CORNERS,
    FADE,
    SUNLIGHT,
    STRENGTHS,
    SUN,
    WHITE,
    HAND,
    EXPLODE,
    ENTOURAGE,
    EXPOSURE,
];

/// The range of the line weight of silhouettes, in millimeters.
pub const SILHOUETTE_RANGE: (f64, f64) = (0.1, 3.0);

/// The largest strength of the sun and of the sky, in percent.
pub const MAX_LIGHT: u8 = 200;

/// Fading toward the background with depth, in percent. The depth runs from 0 at the nearest to
/// 100 at the farthest point of the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fade {
    /// The depth where fading starts.
    pub start: u8,
    /// The depth where it is strongest, not before `start`.
    pub end: u8,
    /// How much of the background shows there, 1 to 100.
    pub strength: u8,
}

impl Default for Fade {
    fn default() -> Self {
        Self {
            start: 30,
            end: 100,
            strength: 60,
        }
    }
}

impl Fade {
    /// Whether every number is in range.
    #[must_use]
    pub const fn valid(self) -> bool {
        self.start <= self.end && self.end <= 100 && self.strength >= 1 && self.strength <= 100
    }
}

/// The strengths of the light in percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Strengths {
    /// The sun, 0 to [`MAX_LIGHT`]; it matters with the light of sun and sky.
    pub sun: u8,
    /// The light from everywhere else, 0 to [`MAX_LIGHT`]; it matters with the same light.
    pub sky: u8,
    /// How dark cast shadows are, 0 to 100.
    pub shadow: u8,
}

impl Default for Strengths {
    fn default() -> Self {
        Self {
            sun: 100,
            sky: 100,
            shadow: 60,
        }
    }
}

impl Strengths {
    /// Whether every number is in range.
    #[must_use]
    pub const fn valid(self) -> bool {
        self.sun <= MAX_LIGHT && self.sky <= MAX_LIGHT && self.shadow <= 100
    }
}

/// The three numbers of `text`, separated by commas.
fn three(text: &str) -> Option<[u8; 3]> {
    let mut parts = text.split(',').map(|v| v.parse().ok());
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(out)
}

/// The display of a 3D view on top of its visual style.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Whether consistent colors have edges; the other styles say so themselves.
    pub edges: bool,
    /// Whether lines and edges are smoothed.
    pub smooth: bool,
    /// The transparency of faces in percent, 0 to 100.
    pub transparency: u8,
    /// The line weight of the silhouettes in millimeters; `None` draws none.
    pub silhouettes: Option<f64>,
    /// Whether the model casts shadows of the sun.
    pub shadows: bool,
    /// Whether corners are darker than open places.
    pub corners: bool,
    /// Fading with depth; `None` is off.
    pub fade: Option<Fade>,
    /// Whether sun and sky light the faces, instead of a light at the eye.
    pub sunlight: bool,
    /// The strengths of the light.
    pub strengths: Strengths,
    /// Where and when the sun shines.
    pub sun: Setting,
    /// Whether every element is white, like a model of cardboard.
    pub white: bool,
    /// How loose the edges are drawn by hand in percent, 0 to 100; 0 draws them straight.
    pub hand: u8,
    /// How far the building is taken apart.
    pub explode: Explode,
    /// Whether people and trees stand in its pictures and on sheets.
    pub entourage: bool,
    /// The exposure of the realistic style in percent; `None` is automatic.
    pub exposure: Option<u16>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            edges: false,
            smooth: true,
            transparency: 0,
            silhouettes: None,
            shadows: false,
            corners: false,
            fade: None,
            sunlight: false,
            strengths: Strengths::default(),
            // In the morning a building throws a shadow to see; at noon it hides its own.
            sun: Setting {
                time: (10, 0),
                ..Setting::default()
            },
            white: false,
            hand: 0,
            explode: Explode::default(),
            entourage: false,
            exposure: None,
        }
    }
}

const fn on(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

impl Look {
    /// The look of a view of `style` that stores no choice of its own: the realistic style has
    /// the shadows of the sun and darker corners.
    #[must_use]
    pub fn usual(style: VisualStyle) -> Self {
        let lit = style == VisualStyle::Realistic;
        Self {
            shadows: lit,
            corners: lit,
            ..Self::default()
        }
    }

    /// The look with the settings that `setting` finds by key; what is missing or not readable
    /// takes its default.
    #[must_use]
    pub fn read<'a>(setting: impl Fn(&str) -> Option<&'a str>) -> Self {
        Self::read_as(VisualStyle::default(), setting)
    }

    /// [`Self::read`] of a view of `style`.
    #[must_use]
    pub fn read_as<'a>(style: VisualStyle, setting: impl Fn(&str) -> Option<&'a str>) -> Self {
        let default = Self::usual(style);
        let flag = |key, default| match setting(key) {
            Some("on") => true,
            Some("off") => false,
            _ => default,
        };
        let (min, max) = SILHOUETTE_RANGE;
        let percent = |key, default| {
            setting(key)
                .and_then(|v| v.parse().ok())
                .filter(|v| *v <= 100)
                .unwrap_or(default)
        };
        Self {
            edges: flag(EDGES, default.edges),
            smooth: flag(SMOOTH, default.smooth),
            transparency: percent(TRANSPARENCY, default.transparency),
            silhouettes: setting(SILHOUETTES)
                .and_then(|v| v.parse().ok())
                .filter(|v| (min..=max).contains(v)),
            shadows: flag(SHADOWS, default.shadows),
            corners: flag(CORNERS, default.corners),
            fade: setting(FADE)
                .and_then(three)
                .map(|[start, end, strength]| Fade {
                    start,
                    end,
                    strength,
                })
                .filter(|f| f.valid()),
            sunlight: flag(SUNLIGHT, default.sunlight),
            strengths: setting(STRENGTHS)
                .and_then(three)
                .map(|[sun, sky, shadow]| Strengths { sun, sky, shadow })
                .filter(|s| s.valid())
                .unwrap_or(default.strengths),
            sun: setting(SUN).and_then(Setting::parse).unwrap_or(default.sun),
            white: flag(WHITE, default.white),
            hand: percent(HAND, default.hand),
            explode: setting(EXPLODE)
                .and_then(explode::parse)
                .unwrap_or(default.explode),
            entourage: flag(ENTOURAGE, default.entourage),
            exposure: setting(EXPOSURE)
                .and_then(|v| v.parse().ok())
                .filter(|v| (EXPOSURE_RANGE.0..=EXPOSURE_RANGE.1).contains(v)),
        }
    }

    /// Every choice with its key, as text.
    #[must_use]
    pub fn settings(&self) -> [(&'static str, String); 15] {
        [
            (EDGES, on(self.edges).to_owned()),
            (SMOOTH, on(self.smooth).to_owned()),
            (TRANSPARENCY, self.transparency.to_string()),
            (
                SILHOUETTES,
                self.silhouettes
                    .map_or_else(|| on(false).to_owned(), |w| w.to_string()),
            ),
            (SHADOWS, on(self.shadows).to_owned()),
            (CORNERS, on(self.corners).to_owned()),
            (
                FADE,
                self.fade.map_or_else(
                    || on(false).to_owned(),
                    |f| format!("{},{},{}", f.start, f.end, f.strength),
                ),
            ),
            (SUNLIGHT, on(self.sunlight).to_owned()),
            (
                STRENGTHS,
                format!(
                    "{},{},{}",
                    self.strengths.sun, self.strengths.sky, self.strengths.shadow
                ),
            ),
            (SUN, self.sun.to_text()),
            (WHITE, on(self.white).to_owned()),
            (HAND, self.hand.to_string()),
            (
                EXPLODE,
                format!("{},{}", self.explode.storeys, self.explode.tops),
            ),
            (ENTOURAGE, on(self.entourage).to_owned()),
            (
                EXPOSURE,
                self.exposure
                    .map_or_else(|| on(false).to_owned(), |e| e.to_string()),
            ),
        ]
    }

    /// Every key with the value a view stores: none for a default.
    #[must_use]
    pub fn changes(&self) -> [(&'static str, Option<String>); 15] {
        self.changes_as(VisualStyle::default())
    }

    /// [`Self::changes`] of a view of `style`.
    #[must_use]
    pub fn changes_as(&self, style: VisualStyle) -> [(&'static str, Option<String>); 15] {
        let default = Self::usual(style).settings();
        let mut at = default.into_iter();
        self.settings().map(|(key, value)| {
            let plain = at.next().is_some_and(|(_, d)| d == value);
            (key, (!plain).then_some(value))
        })
    }
}

/// The look a view record with `values` stores itself.
#[must_use]
pub fn stored(style: VisualStyle, values: &[Option<Value>]) -> Look {
    let at = crate::types::model_view::SETTINGS;
    Look::read_as(style, |key| view_settings::get(values, at, key))
}

/// The style and the look the 3D view `view` is displayed with: its template's when the template
/// sets the display, else its own. `None` for what is not a 3D view.
#[must_use]
pub fn of_view(snapshot: &Snapshot, view: &Object) -> Option<(VisualStyle, Look)> {
    if spatial::type_of(snapshot, view.id).as_deref() != Some(MODEL_VIEW) {
        return None;
    }
    let own = model_view::ModelView::from_values(&view.values).filter(|v| !v.is_drawing())?;
    Some(
        graphics::template_of(snapshot, MODEL_VIEW, &view.values)
            .and_then(|t| t.display())
            .unwrap_or_else(|| (own.style, stored(own.style, &view.values))),
    )
}

/// How a section or an elevation is presented.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawn {
    /// The line weight around the building at 1:100, in millimeters; `None` draws no outline.
    pub outline: Option<f64>,
    /// Whether what stands before a face throws a shadow on it.
    pub shadows: bool,
    /// How dark the shadows are in percent, 0 to 100.
    pub strength: u8,
    /// How far lines fade; `None` is off.
    pub fade: Option<Fade>,
    /// Where and when the sun shines; `None` is the light of drawings, which falls from the upper
    /// left at 45 degrees on every side of the building.
    pub sun: Option<Setting>,
}

impl Default for Drawn {
    fn default() -> Self {
        Self {
            outline: None,
            shadows: false,
            strength: Strengths::default().shadow,
            fade: None,
            sun: None,
        }
    }
}

impl Drawn {
    /// Whether anything is drawn differently.
    #[must_use]
    pub const fn plain(&self) -> bool {
        self.outline.is_none() && !self.shadows && self.fade.is_none()
    }

    /// What `look` says about drawings.
    #[must_use]
    pub fn of(look: &Look) -> Self {
        Self {
            outline: look.silhouettes,
            shadows: look.shadows,
            strength: look.strengths.shadow,
            fade: look.fade,
            sun: look.sunlight.then_some(look.sun),
        }
    }

    /// The same as the look of a view template, which has the sun of the light where the drawing
    /// has a sun.
    #[must_use]
    pub fn look(&self) -> Look {
        let look = Look::default();
        Look {
            silhouettes: self.outline,
            shadows: self.shadows,
            fade: self.fade,
            strengths: Strengths {
                shadow: self.strength,
                ..look.strengths
            },
            sunlight: self.sun.is_some(),
            sun: self.sun.unwrap_or(look.sun),
            ..look
        }
    }

    /// Every key with the value a view stores: none for a default.
    pub fn changes(&self) -> impl Iterator<Item = (&'static str, Option<String>)> + use<> {
        let sun = self.sun.map(|s| s.to_text());
        self.look()
            .changes()
            .into_iter()
            .filter(|(key, _)| [SILHOUETTES, SHADOWS, FADE, STRENGTHS].contains(key))
            .chain([(SUN, sun)])
    }
}

/// How the section or elevation `view` is presented: as its template says when the template sets
/// the display, else as its own settings do. `None` for what is not a section or elevation.
#[must_use]
pub fn drawn(snapshot: &Snapshot, view: &Object) -> Option<Drawn> {
    if spatial::type_of(snapshot, view.id).as_deref() != Some(MODEL_VIEW) {
        return None;
    }
    model_view::ModelView::from_values(&view.values).filter(|v| v.is_drawing())?;
    let of_template = graphics::template_of(snapshot, MODEL_VIEW, &view.values)
        .and_then(|t| t.display())
        .map(|(_, look)| Drawn::of(&look));
    Some(of_template.unwrap_or_else(|| {
        let at = crate::types::model_view::SETTINGS;
        let sun = view_settings::get(&view.values, at, SUN).and_then(Setting::parse);
        Drawn {
            sun,
            ..Drawn::of(&stored(VisualStyle::default(), &view.values))
        }
    }))
}

/// The view `id` as [`of_view`] displays it.
#[must_use]
pub fn of(snapshot: &Snapshot, id: ObjectId) -> Option<(VisualStyle, Look)> {
    of_view(snapshot, spatial::get(snapshot, id)?.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_reads_back_and_stores_only_what_differs() {
        let look = Look {
            edges: true,
            smooth: false,
            transparency: 40,
            silhouettes: Some(0.5),
            shadows: true,
            corners: true,
            fade: Some(Fade::default()),
            sunlight: true,
            strengths: Strengths {
                sun: 150,
                sky: 80,
                shadow: 30,
            },
            sun: Setting {
                latitude: -33.9,
                ..Setting::default()
            },
            white: true,
            entourage: true,
            exposure: Some(120),
            hand: 50,
            explode: Explode {
                storeys: 3.0,
                tops: 1.5,
            },
        };
        let read = |look: &Look| {
            let changes = look.changes();
            Look::read(|key| {
                changes
                    .iter()
                    .find(|(k, _)| *k == key)
                    .and_then(|(_, v)| v.as_deref())
            })
        };
        assert_eq!(read(&look), look);
        assert_eq!(
            look.changes().iter().filter(|(_, v)| v.is_some()).count(),
            15
        );
        assert!(Look::default().changes().iter().all(|(_, v)| v.is_none()));
    }

    #[test]
    fn what_cannot_be_read_takes_its_default() {
        for bad in ["", "101", "-1", "NaN", "yes", "1e9", "1,2,3,4", "0,100,101"] {
            // "101" is an exposure, so that key is asked about on its own below.
            let read = Look::read(|key| (key != EXPOSURE).then_some(bad));
            assert_eq!(read, Look::default(), "{bad}");
        }
        for bad in ["", "9", "401", "-1", "off"] {
            let read = Look::read(|key| (key == EXPOSURE).then_some(bad));
            assert_eq!(read.exposure, None, "{bad}");
        }
        // Far before near is no fade, though the numbers are strengths.
        assert_eq!(Look::read(|_| Some("90,10,50")).fade, None);
    }
}
