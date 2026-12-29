//! What is made on a region of the site: pavers laid in a pattern and the watering of what grows
//! there. The region keeps what was chosen as text; the joints, the sprinklers, the pipes and how
//! long they run are worked out from its outline.

use arc_doc::{Object, Value};
use serde::{Deserialize, Serialize};

use crate::tiling::{self, Laid, Sheet, Tiling};
use crate::types::{self, site_region as field};
use crate::{floor, topo};

type P = [f64; 2];

/// The longest text a region keeps for its works, in bytes.
pub const MAX_BYTES: u64 = 2048;
/// The range of the distance between two sprinklers, or two drippers on a line, in meters.
pub const SPACING_RANGE: (f64, f64) = (0.1, 20.0);
/// The range of the distance between two drip lines, in meters.
pub const ROW_RANGE: (f64, f64) = (0.1, 5.0);
/// The range of what one sprinkler or dripper gives, in liters an hour.
pub const HEAD_RANGE: (f64, f64) = (0.5, 5000.0);
/// The range of what the tap or the pump gives, in liters a minute.
pub const SOURCE_RANGE: (f64, f64) = (1.0, 2000.0);
/// The range of the water wanted, in millimeters a day.
pub const NEED_RANGE: (f64, f64) = (0.1, 30.0);
/// The most sprinklers or drippers of one region.
const MOST: usize = 20_000;

/// The most pavers drawn on one region.
const MOST_DRAWN: f64 = 4000.0;

/// How the water comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// Sprinklers, each as far from the next as it throws.
    #[default]
    Sprinkler,
    /// Lines with drippers.
    Drip,
}

/// The watering of a region.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Watering {
    /// How the water comes.
    pub way: Way,
    /// The distance between two sprinklers, or two drippers on a line, in meters.
    pub spacing: f64,
    /// The distance between two drip lines, in meters.
    pub row: f64,
    /// What one sprinkler or dripper gives, in liters an hour.
    pub head: f64,
    /// What the tap or the pump gives, in liters a minute.
    pub source: f64,
    /// The water wanted, in millimeters a day.
    pub need: f64,
}

impl Default for Watering {
    fn default() -> Self {
        Self::of(Way::Sprinkler)
    }
}

impl Watering {
    /// The usual watering of its kind.
    #[must_use]
    pub const fn of(way: Way) -> Self {
        let (spacing, row, head) = match way {
            Way::Sprinkler => (4.0, 4.0, 200.0),
            Way::Drip => (0.33, 0.5, 2.0),
        };
        Self {
            way,
            spacing,
            row,
            head,
            source: 30.0,
            need: 5.0,
        }
    }

    /// Whether the numbers make sense.
    #[must_use]
    pub fn valid(&self) -> bool {
        let within = |v: f64, r: (f64, f64)| (r.0..=r.1).contains(&v);
        within(self.spacing, SPACING_RANGE)
            && within(self.row, ROW_RANGE)
            && within(self.head, HEAD_RANGE)
            && within(self.source, SOURCE_RANGE)
            && within(self.need, NEED_RANGE)
    }
}

/// What is made on a region.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Works {
    /// The pavers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paving: Option<Tiling>,
    /// The watering.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watering: Option<Watering>,
}

impl Works {
    /// The works of the region with `values`.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Self {
        let kept: Self = types::text(values, field::WORKS)
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_default();
        Self {
            paving: kept.paving.filter(Tiling::valid),
            watering: kept.watering.filter(Watering::valid),
        }
    }

    /// The works of the region `object`.
    #[must_use]
    pub fn of(object: &Object) -> Self {
        Self::from_values(&object.values)
    }

    /// The lines they are drawn with on the region with `outline`: the joints of the pavers, the
    /// pipes and a cross at each sprinkler.
    #[must_use]
    pub fn lines(&self, outline: &[P]) -> Vec<[P; 2]> {
        let mut out = self
            .paving
            .as_ref()
            .and_then(|t| Some(tiling::joints(&sheet(outline)?, &drawn(outline, t))))
            .unwrap_or_default();
        if let Some((w, water)) = self.watering.and_then(|w| Some((w, water(outline, &w)?))) {
            out.extend(water.pipes);
            if w.way == Way::Sprinkler {
                const ARM: f64 = 0.2;
                for [x, y] in water.heads {
                    out.push([[x - ARM, y], [x + ARM, y]]);
                    out.push([[x, y - ARM], [x, y + ARM]]);
                }
            }
        }
        out
    }
}

/// The pavers as they are drawn: on a large area several stand for one, so that a view stays quick.
fn drawn(outline: &[P], t: &Tiling) -> Tiling {
    let pavers = topo::area(outline).abs() / (t.size[0] * t.size[1]);
    let times = (pavers / MOST_DRAWN).sqrt().ceil().max(1.0);
    Tiling {
        size: t.size.map(|s| s * times),
        ..t.clone()
    }
}

/// The region with `outline` as a sheet of pavers, along its longest side.
fn sheet(outline: &[P]) -> Option<Sheet> {
    let (a, b) = longest(outline)?;
    Some(Sheet {
        loops: vec![outline.to_vec()],
        angle: (b[1] - a[1]).atan2(b[0] - a[0]),
        origin: Some(a),
        foot: None,
        wall: None,
    })
}

fn distance(a: P, b: P) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// The longest side of `outline`.
fn longest(outline: &[P]) -> Option<(P, P)> {
    (outline.iter().zip(outline.iter().cycle().skip(1)))
        .map(|(a, b)| (*a, *b))
        .max_by(|a, b| distance(a.0, a.1).total_cmp(&distance(b.0, b.1)))
}

/// What the pavers on a region with `outline` take.
#[must_use]
pub fn paved(outline: &[P], t: &Tiling) -> Option<Laid> {
    tiling::laid(&[sheet(outline)?], t)
}

/// The watering of a region worked out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Water {
    /// The sprinklers or the drippers.
    pub heads: Vec<P>,
    /// The pipes and the drip lines.
    pub pipes: Vec<[P; 2]>,
    /// The length of the pipes, in meters.
    pub length: f64,
    /// What all give together, in liters an hour.
    pub flow: f64,
    /// How many valves the source needs: each part of the region gets water after the other.
    pub zones: usize,
    /// How long each part runs a day, in minutes.
    pub minutes: f64,
    /// The water of a day, in cubic meters.
    pub daily: f64,
}

/// The parts of the rows `step` apart over `outline`, along its longest side, the first one
/// `from` inside it.
fn rows(outline: &[P], step: f64, from: f64) -> Vec<[P; 2]> {
    let Some((a, b)) = longest(outline) else {
        return Vec::new();
    };
    let length = distance(a, b).max(1.0e-9);
    let u = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
    rows_along(outline, u, step, from)
}

/// The parts over `outline` of lines along the direction `u`, `step` apart, the first one `from`
/// inside it.
pub(crate) fn rows_along(outline: &[P], u: P, step: f64, from: f64) -> Vec<[P; 2]> {
    let into = |p: P| [p[0] * u[0] + p[1] * u[1], p[1] * u[0] - p[0] * u[1]];
    let back = |x: f64, y: f64| [x * u[0] - y * u[1], x * u[1] + y * u[0]];
    let ring: Vec<P> = outline.iter().map(|p| into(*p)).collect();
    let low = ring.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
    let high = ring.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    let mut out = Vec::new();
    let mut y = low + from;
    while y < high - 1.0e-6 && out.len() < MOST {
        let mut at: Vec<f64> = (ring.iter().zip(ring.iter().cycle().skip(1)))
            .filter(|(p, q)| (p[1] > y) != (q[1] > y))
            .map(|(p, q)| p[0] + (q[0] - p[0]) * (y - p[1]) / (q[1] - p[1]))
            .collect();
        at.sort_by(f64::total_cmp);
        out.extend(at.chunks_exact(2).map(|c| [back(c[0], y), back(c[1], y)]));
        y += step;
    }
    out
}

/// Points along the line from `a` to `b` at most `step` apart, both ends included.
fn along(a: P, b: P, step: f64) -> Vec<P> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "cut to a small count"
    )]
    let parts = (distance(a, b) / step - 1.0e-6)
        .ceil()
        .clamp(1.0, 100_000.0) as u32;
    (0..=parts)
        .map(|k| {
            let t = f64::from(k) / f64::from(parts);
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        })
        .collect()
}

/// Lays the watering `w` over the region with `outline`; `None` when it needs too many heads.
#[must_use]
pub fn water(outline: &[P], w: &Watering) -> Option<Water> {
    let area = topo::area(outline).abs();
    let each = w.spacing * if w.way == Way::Drip { w.row } else { w.spacing };
    let edge = topo::measure(outline).length;
    #[expect(clippy::cast_precision_loss, reason = "a small count")]
    let most = MOST as f64;
    if !w.valid() || area < 0.1 || (area / each + edge / w.spacing) > most {
        return None;
    }
    let mut out = Water {
        pipes: (outline.iter().zip(outline.iter().cycle().skip(1)))
            .map(|(a, b)| [*a, *b])
            .collect(),
        ..Water::default()
    };
    // The main pipe goes around the region; it feeds every row at its end.
    match w.way {
        Way::Drip => {
            for [a, b] in rows(outline, w.row, w.row / 2.0) {
                out.heads.extend(along(a, b, w.spacing));
                out.pipes.push([a, b]);
            }
        }
        Way::Sprinkler => {
            // Corners first, then the edges, then what is left inside.
            for [a, b] in out.pipes.clone() {
                let mut points = along(a, b, w.spacing);
                points.pop();
                out.heads.extend(points);
            }
            let border = out.heads.clone();
            for [a, b] in rows(outline, w.spacing, w.spacing) {
                let inner: Vec<P> = along(a, b, w.spacing)
                    .into_iter()
                    .filter(|p| {
                        floor::inside(outline, *p)
                            && border.iter().all(|q| distance(*p, *q) > w.spacing * 0.6)
                    })
                    .collect();
                if !inner.is_empty() {
                    out.pipes.push([a, b]);
                    out.heads.extend(inner);
                }
            }
        }
    }
    out.length = out.pipes.iter().map(|[a, b]| distance(*a, *b)).sum();
    #[expect(clippy::cast_precision_loss, reason = "a small count")]
    let heads = out.heads.len() as f64;
    out.flow = heads * w.head;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a small count"
    )]
    let zones = (out.flow / (w.source * 60.0)).ceil().clamp(1.0, 1.0e6) as usize;
    out.zones = zones;
    // Some of it blows away or runs off.
    let reaches = match w.way {
        Way::Sprinkler => 0.75,
        Way::Drip => 0.9,
    };
    out.daily = area * w.need / reaches / 1000.0;
    out.minutes = out.daily * 1000.0 / out.flow.max(1.0e-9) * 60.0;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAWN: [P; 4] = [[0.0, 0.0], [12.0, 0.0], [12.0, 8.0], [0.0, 8.0]];

    #[test]
    fn sprinklers_stand_head_to_head_and_run_for_what_the_lawn_needs() {
        let w = Watering::default();
        let laid = water(&LAWN, &w).unwrap();
        // Five times three at 4 m less the middle row's ends, which stand on the edge already.
        assert_eq!(laid.heads.len(), 12, "{:?}", laid.heads);
        assert!((laid.flow - 2400.0).abs() < 1.0e-9);
        assert_eq!(laid.zones, 2);
        assert!((laid.daily - 96.0 * 5.0 / 0.75 / 1000.0).abs() < 1.0e-9);
        assert!((laid.minutes - 16.0).abs() < 1.0e-6);
        assert!((laid.length - 52.0).abs() < 1.0e-6);
    }

    #[test]
    fn drip_lines_fill_a_bent_bed_and_pavers_are_counted() {
        let bed = [
            [0.0, 0.0],
            [6.0, 0.0],
            [6.0, 2.0],
            [2.0, 2.0],
            [2.0, 5.0],
            [0.0, 5.0],
        ];
        let laid = water(&bed, &Watering::of(Way::Drip)).unwrap();
        // Four rows of 6 m and six of 2 m inside, and 22 m around.
        assert!((laid.length - 58.0).abs() < 1.0e-6, "{}", laid.length);
        assert_eq!(laid.zones, 1);
        let t = Tiling {
            size: [0.2, 0.1],
            ..Tiling::default()
        };
        assert_eq!(paved(&bed, &t).unwrap().whole, 900);
        let works = Works {
            paving: Some(t),
            watering: None,
        };
        let text = serde_json::to_string(&works).unwrap();
        assert_eq!(serde_json::from_str::<Works>(&text).unwrap(), works);
        assert!(works.lines(&bed).len() > 50);
    }
}
