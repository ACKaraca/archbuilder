//! Maps of the ground: the view setting `ground_map` of a plan or a 3D view names what colors the
//! terrain — its slope, its height or the direction it falls in — and a legend gives each class
//! its color and its area.
//!
//! The setting is the word of [`By`], followed by the numbers between two classes where the view
//! has its own: `slope;5;10;20` (percent), `height;101;102.5` (meters). What cannot be read is as
//! if it were not set.

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

use arc_base::math::Point2;
use arc_base::{Color, ObjectId};
use arc_doc::{Object, Snapshot};
use arc_draft::display::{Primitive, Shape};
use arc_geom::{Polyline2, PolylineVertex};

use crate::color_scheme;
use crate::coordinates::Coordinates;
use crate::schedule::plain;
use crate::terrain::{Piece, clip_convex};
use crate::topo::{self, SLIVER, clip};
use crate::types::{PLAN_VIEW, TERRAIN};
use crate::{crop, plan, spatial, view, view_settings};

/// The view setting that names the map.
pub const VIEW_SETTING: &str = "ground_map";
/// The slopes between two classes of a view without its own, in percent.
const SLOPES: [f64; 6] = [2.0, 5.0, 10.0, 15.0, 30.0, 45.0];
/// Ground less steep than this, in percent, falls in no direction.
const FLAT: f64 = 1.0;
/// The gentle and the steep end of the slopes, over yellow in the middle.
const SLOPE_RAMP: [[f32; 3]; 3] = [[0.30, 0.66, 0.36], [0.97, 0.85, 0.35], [0.80, 0.20, 0.18]];
/// The low and the high end of the heights, over sand in the middle.
const HEIGHT_RAMP: [[f32; 3]; 3] = [[0.22, 0.52, 0.42], [0.93, 0.83, 0.55], [0.52, 0.33, 0.24]];
/// North, northeast, east and so on.
const DIRECTIONS: [[f32; 3]; 8] = [
    [0.25, 0.45, 0.85],
    [0.25, 0.70, 0.80],
    [0.30, 0.70, 0.40],
    [0.70, 0.80, 0.25],
    [0.95, 0.75, 0.20],
    [0.92, 0.50, 0.20],
    [0.82, 0.28, 0.35],
    [0.58, 0.35, 0.75],
];
const LEVEL: [f32; 3] = [0.72, 0.72, 0.70];

/// What the ground is colored by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// How steep it is.
    Slope,
    /// How high it lies.
    Height,
    /// Where it falls to.
    Direction,
}

impl By {
    /// All of them.
    pub const ALL: [Self; 3] = [Self::Slope, Self::Height, Self::Direction];

    /// The word kept in the view.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Slope => "slope",
            Self::Height => "height",
            Self::Direction => "direction",
        }
    }

    /// The map named by `word`.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.word() == word)
    }
}

/// The map a view shows.
#[derive(Debug, Clone, PartialEq)]
pub struct GroundMap {
    /// What colors the ground.
    pub by: By,
    /// The rising numbers between two classes, percent of slope or meters of height; empty for
    /// classes by themselves.
    pub bands: Vec<f64>,
}

impl GroundMap {
    /// The map after `old`, as one button steps through them: slope, height, direction, none.
    #[must_use]
    pub fn next(old: Option<&Self>) -> Option<Self> {
        let by = match old.map(|m| m.by) {
            None => By::Slope,
            Some(By::Slope) => By::Height,
            Some(By::Height) => By::Direction,
            Some(By::Direction) => return None,
        };
        Some(Self {
            by,
            bands: Vec::new(),
        })
    }

    /// The map as the setting keeps it.
    #[must_use]
    pub fn text(&self) -> String {
        let bands = self.bands.iter().map(|b| format!(";{b}"));
        self.by.word().to_owned() + &bands.collect::<String>()
    }

    /// The map written in `text`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (word, bands) = text
            .split_once(';')
            .map_or((text, None), |(w, b)| (w, Some(b)));
        Some(Self {
            by: By::parse(word)?,
            bands: bands.map_or(Some(Vec::new()), color_scheme::bands)?,
        })
    }
}

/// The map the view `view` shows, when it has one.
#[must_use]
pub fn of_view(snapshot: &Snapshot, view: ObjectId) -> Option<GroundMap> {
    GroundMap::parse(&view_settings::of_view(snapshot, view, VIEW_SETTING)?)
}

/// One line of the legend with its ground.
#[derive(Debug, Clone, PartialEq)]
pub struct Class {
    /// What the ground has in common, as written in the legend.
    pub value: String,
    /// Its color.
    pub color: Color,
    /// Its area in plan, in square meters.
    pub area: f64,
    /// The ground.
    pub pieces: Vec<Piece>,
}

/// How steep a piece is, in percent.
fn slope(piece: &Piece) -> f64 {
    piece.plane.grad[0].hypot(piece.plane.grad[1]) * 100.0
}

/// The color `t` of the way, 0 to 1, along a ramp.
fn blend([a, b, c]: [[f32; 3]; 3], t: f32) -> Color {
    let (from, to, t) = if t < 0.5 {
        (a, b, t * 2.0)
    } else {
        (b, c, t * 2.0 - 1.0)
    };
    let mix = |k: usize| from[k] + (to[k] - from[k]) * t;
    Color::new(mix(0), mix(1), mix(2), 1.0)
}

/// The classes of the ground of `terrains`, those without ground left out.
#[must_use]
pub fn classes(
    snapshot: &Snapshot,
    terrains: &[ObjectId],
    map: &GroundMap,
    separator: char,
) -> Vec<Class> {
    let graded = |id: &ObjectId| topo::graded(snapshot, spatial::get(snapshot, *id)?.as_ref()).ok();
    let pieces: Vec<Piece> = terrains
        .iter()
        .filter_map(graded)
        .flat_map(|g| g.pieces)
        .collect();
    let mut out = match map.by {
        By::Direction => directions(snapshot, pieces),
        By::Slope => {
            let own = !map.bands.is_empty();
            let bands = if own { &map.bands[..] } else { &SLOPES };
            let mut out = empty(bands, " %", SLOPE_RAMP, separator);
            for piece in pieces {
                let at = bands.partition_point(|b| *b <= slope(&piece));
                if let Some(class) = out.get_mut(at) {
                    class.pieces.push(piece);
                }
            }
            out
        }
        By::Height => heights(pieces, &map.bands, separator),
    };
    for class in &mut out {
        class.area = class.pieces.iter().map(|p| topo::area(&p.points)).sum();
    }
    out.retain(|c| c.area > SLIVER);
    out
}

/// The classes between `bands` without their ground.
fn empty(bands: &[f64], unit: &str, ramp: [[f32; 3]; 3], separator: char) -> Vec<Class> {
    let written = |v: &f64| plain(*v).replace('.', &separator.to_string());
    (0..=bands.len())
        .map(|n| {
            let low = n.checked_sub(1).and_then(|n| bands.get(n)).map(written);
            let high = bands.get(n).map(written);
            #[allow(clippy::cast_precision_loss, reason = "a small count")]
            let t = n as f32 / bands.len().max(1) as f32;
            Class {
                value: match (low, high) {
                    (Some(l), Some(h)) => format!("{l} – {h}{unit}"),
                    (Some(l), None) => format!("≥ {l}{unit}"),
                    (None, Some(h)) => format!("< {h}{unit}"),
                    (None, None) => "–".to_owned(),
                },
                color: blend(ramp, t),
                area: 0.0,
                pieces: Vec::new(),
            }
        })
        .collect()
}

fn heights(pieces: Vec<Piece>, own: &[f64], separator: char) -> Vec<Class> {
    let (low, high) = pieces
        .iter()
        .flat_map(|p| p.points.iter().map(|&q| p.plane.z(q)))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| {
            (lo.min(z), hi.max(z))
        });
    let bands = if own.is_empty() {
        color_scheme::round_bands(low, high, 1.0)
    } else {
        own.to_vec()
    };
    let mut out = empty(&bands, " m", HEIGHT_RAMP, separator);
    for piece in pieces {
        let mut rest = piece.points;
        for (n, class) in out.iter_mut().enumerate() {
            let points = match bands.get(n) {
                Some(top) => {
                    let below = clip(&rest, |p| top - piece.plane.z(p));
                    rest = clip(&rest, |p| piece.plane.z(p) - top);
                    below
                }
                None => std::mem::take(&mut rest),
            };
            if points.len() > 2 {
                class.pieces.push(Piece {
                    points,
                    plane: piece.plane,
                    upper: None,
                });
            }
        }
    }
    out
}

fn directions(snapshot: &Snapshot, pieces: Vec<Piece>) -> Vec<Class> {
    let words: [&str; 9] = if spatial::language(snapshot) == Some("tr") {
        [
            "Kuzey",
            "Kuzeydoğu",
            "Doğu",
            "Güneydoğu",
            "Güney",
            "Güneybatı",
            "Batı",
            "Kuzeybatı",
            "Düz",
        ]
    } else {
        [
            "North",
            "Northeast",
            "East",
            "Southeast",
            "South",
            "Southwest",
            "West",
            "Northwest",
            "Level",
        ]
    };
    let mut out: Vec<Class> = words
        .iter()
        .zip(DIRECTIONS.iter().chain([&LEVEL]))
        .map(|(word, [r, g, b])| Class {
            value: (*word).to_owned(),
            color: Color::new(*r, *g, *b, 1.0),
            area: 0.0,
            pieces: Vec::new(),
        })
        .collect();
    let north = Coordinates::of(snapshot).true_north;
    for piece in pieces {
        let at = if slope(&piece) < FLAT {
            8
        } else {
            // Clockwise from north, down the slope.
            let [x, y] = piece.plane.grad;
            let azimuth = (FRAC_PI_2 + north - (-y).atan2(-x)).rem_euclid(TAU);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "0 to 8"
            )]
            let sector = (azimuth / FRAC_PI_4).round() as usize;
            sector % 8
        };
        if let Some(class) = out.get_mut(at) {
            class.pieces.push(piece);
        }
    }
    out
}

/// The terrains that the plan or 3D view `view` draws.
#[must_use]
pub fn terrains(snapshot: &Snapshot, view: &Object) -> Vec<ObjectId> {
    let plan = spatial::type_of(snapshot, view.id).as_deref() == Some(PLAN_VIEW);
    let drawn = !plan
        || view_settings::of_view(snapshot, view.id, plan::SITE_VIEW).is_some()
        || view::levels_of(snapshot, view)
            .is_some_and(|(storey, ..)| topo::draws_site(snapshot, storey));
    if !drawn {
        return Vec::new();
    }
    spatial::objects(snapshot, TERRAIN)
        .iter()
        .filter(|t| !crate::phase::is_demolished(snapshot, t.id))
        .map(|t| t.id)
        .collect()
}

/// The fills of the map of the plan `view`, none without one. `paint` gives a color as it shows on
/// the paper or the screen.
#[must_use]
pub fn fills(snapshot: &Snapshot, view: &Object, paint: impl Fn(Color) -> Color) -> Vec<Primitive> {
    let Some(map) = of_view(snapshot, view.id) else {
        return Vec::new();
    };
    let view = crop::effective(snapshot, view);
    let window = crop::of(&view.values).map(|c| c.corners());
    let mut out = Vec::new();
    for class in classes(snapshot, &terrains(snapshot, &view), &map, '.') {
        let color = paint(class.color);
        for mut piece in class.pieces {
            if crate::terrain::double_area(&piece.points) < 0.0 {
                piece.points.reverse();
            }
            let points = match &window {
                // The piece is convex, the crop need not be.
                Some(w) => clip_convex(w, &piece.points),
                None => piece.points,
            };
            if points.len() < 3 {
                continue;
            }
            let vertices = overlapping(&points)
                .map(|[x, y]| PolylineVertex::new(Point2::new(x, y), 0.0))
                .collect();
            if let Ok(outline) = Polyline2::new(vertices, true) {
                out.push(crate::annotation::primitive(
                    view.id,
                    Shape::Fill(outline),
                    0,
                    color,
                    0.0,
                ));
            }
        }
    }
    out
}

/// The corners of a piece, moved out a little: fills that only touch leave a hairline between
/// them in a print.
fn overlapping(points: &[[f64; 2]]) -> impl Iterator<Item = [f64; 2]> {
    const OUT: f64 = 0.01;
    #[allow(clippy::cast_precision_loss, reason = "a small count")]
    let n = points.len() as f64;
    let middle = [0, 1].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / n);
    points.iter().map(move |p| {
        let d = [p[0] - middle[0], p[1] - middle[1]];
        let l = d[0].hypot(d[1]).max(OUT);
        [p[0] + d[0] / l * OUT, p[1] + d[1] / l * OUT]
    })
}

/// A color of the map as it is printed: light enough for the lines over it.
#[must_use]
pub fn on_paper(c: Color) -> Color {
    let light = |v: f32| v * 0.55 + 0.45;
    Color::new(light(c.r), light(c.g), light(c.b), 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::Plane;

    fn ramp(grad: [f64; 2]) -> Piece {
        Piece {
            points: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            plane: Plane {
                at: [0.0, 0.0],
                z: 0.0,
                grad,
            },
            upper: None,
        }
    }

    #[test]
    fn a_map_reads_back() {
        let map = GroundMap {
            by: By::Slope,
            bands: vec![5.0, 12.5],
        };
        assert_eq!(map.text(), "slope;5;12.5");
        assert_eq!(GroundMap::parse(&map.text()), Some(map));
        assert_eq!(
            GroundMap::parse("direction").map(|m| m.by),
            Some(By::Direction)
        );
        assert_eq!(GroundMap::parse("slope;9;3"), None);
        assert_eq!(GroundMap::parse("wet"), None);
    }

    #[test]
    fn heights_split_a_slope_at_the_numbers() {
        // From 0 to 5 m along x.
        let classes = heights(vec![ramp([0.5, 0.0])], &[1.0, 4.0], ',');
        let areas: Vec<f64> = classes
            .iter()
            .map(|c| c.pieces.iter().map(|p| topo::area(&p.points)).sum())
            .collect();
        for (area, wanted) in areas.iter().zip([20.0, 60.0, 20.0]) {
            assert!((area - wanted).abs() < 1.0e-9, "{areas:?}");
        }
        assert_eq!(classes[1].value, "1 – 4 m");
    }
}
