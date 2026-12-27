//! How a 3D view is displayed beyond its visual style: edges, smooth lines, the transparency of
//! faces and silhouettes.
//!
//! The choices are named settings ([`crate::view_settings`]) of the view, one key each, and only
//! what differs from [`Look::default`] is stored, so a view written before them looks the same. A
//! view template that sets the display stores the style and every choice in its own settings.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value};

use crate::model_view::VisualStyle;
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
/// Every key.
pub const KEYS: [&str; 5] = [STYLE, EDGES, SMOOTH, TRANSPARENCY, SILHOUETTES];

/// The range of the line weight of silhouettes, in millimeters.
pub const SILHOUETTE_RANGE: (f64, f64) = (0.1, 3.0);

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
}

impl Default for Look {
    fn default() -> Self {
        Self {
            edges: false,
            smooth: true,
            transparency: 0,
            silhouettes: None,
        }
    }
}

const fn on(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

impl Look {
    /// The look with the settings that `setting` finds by key; what is missing or not readable
    /// takes its default.
    #[must_use]
    pub fn read<'a>(setting: impl Fn(&str) -> Option<&'a str>) -> Self {
        let default = Self::default();
        let flag = |key, default| match setting(key) {
            Some("on") => true,
            Some("off") => false,
            _ => default,
        };
        let (min, max) = SILHOUETTE_RANGE;
        Self {
            edges: flag(EDGES, default.edges),
            smooth: flag(SMOOTH, default.smooth),
            transparency: setting(TRANSPARENCY)
                .and_then(|v| v.parse().ok())
                .filter(|v| *v <= 100)
                .unwrap_or(default.transparency),
            silhouettes: setting(SILHOUETTES)
                .and_then(|v| v.parse().ok())
                .filter(|v| (min..=max).contains(v)),
        }
    }

    /// Every choice with its key, as text.
    #[must_use]
    pub fn settings(&self) -> [(&'static str, String); 4] {
        [
            (EDGES, on(self.edges).to_owned()),
            (SMOOTH, on(self.smooth).to_owned()),
            (TRANSPARENCY, self.transparency.to_string()),
            (
                SILHOUETTES,
                self.silhouettes
                    .map_or_else(|| on(false).to_owned(), |w| w.to_string()),
            ),
        ]
    }

    /// Every key with the value a view stores: none for a default.
    #[must_use]
    pub fn changes(&self) -> [(&'static str, Option<String>); 4] {
        let default = Self::default().settings();
        let mut at = default.into_iter();
        self.settings().map(|(key, value)| {
            let plain = at.next().is_some_and(|(_, d)| d == value);
            (key, (!plain).then_some(value))
        })
    }
}

/// The look a view record with `values` stores itself.
#[must_use]
pub fn stored(values: &[Option<Value>]) -> Look {
    let at = crate::types::model_view::SETTINGS;
    Look::read(|key| view_settings::get(values, at, key))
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
            .unwrap_or_else(|| (own.style, stored(&view.values))),
    )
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
            4
        );
        assert!(Look::default().changes().iter().all(|(_, v)| v.is_none()));
    }

    #[test]
    fn what_cannot_be_read_takes_its_default() {
        for bad in ["", "101", "-1", "NaN", "yes", "1e9"] {
            assert_eq!(Look::read(|_| Some(bad)), Look::default(), "{bad}");
        }
    }
}
