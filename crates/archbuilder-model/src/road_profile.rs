//! The long section of a road and its cross sections, as numbers and as a drawing on a sheet: the
//! ground as it was, the road with its slopes and curves, what is cut and filled, and the roads it
//! meets. It is worked out from the graded ground and never stored.

use std::collections::HashMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::column_details::{Drawn, Side, width};
use crate::defaults::turkish;
use crate::road::{self, Break};
use crate::spatial;
use crate::terrain::Piece;
use crate::topo::{self, Earthwork};
use crate::types::{self, TERRAIN};

type P = [f64; 2];

/// How far apart the ground is read across the road, and how far beside its edges at most, in
/// meters.
const SAMPLE: f64 = 0.25;
const BESIDE: f64 = 15.0;
/// How much of the untouched ground beside the banks a cross section shows, in meters.
const SHOWN: f64 = 2.0;
/// The most cross sections.
const MOST: usize = 60;
/// The distances of the stations, in meters.
const STEPS: [f64; 9] = [5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0, 500.0, 1000.0];

/// A place along the road.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Station {
    /// How far along the axis.
    pub at: f64,
    /// The height of the ground as it was.
    pub ground: f64,
    /// The height of the road.
    pub road: f64,
}

/// The ground and the road across the axis.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// How far along the axis.
    pub at: f64,
    /// Left of the axis (negative on the right), the height of the ground as it was and as it is.
    pub points: Vec<[f64; 3]>,
    /// The area removed, in square meters.
    pub cut: f64,
    /// The area added, in square meters.
    pub fill: f64,
}

/// A road that meets this one.
#[derive(Debug, Clone, PartialEq)]
pub struct Meeting {
    /// How far along the axis.
    pub at: f64,
    /// The name of the other road.
    pub name: String,
    /// The height of the crossing.
    pub height: f64,
}

/// The road along its axis.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// The name of the road.
    pub name: String,
    /// The length of the axis.
    pub length: f64,
    /// The height along the axis, at most 4 m apart.
    pub line: Vec<Station>,
    /// The changes of the slope with both ends; empty for a road that follows the ground.
    pub breaks: Vec<Break>,
    /// The roads it meets.
    pub meetings: Vec<Meeting>,
    /// The cross sections, at the stations of the drawing.
    pub sections: Vec<Section>,
    /// What the road moves.
    pub work: Earthwork,
}

/// Pieces of ground by the squares of a grid, to find the one at a point.
struct Finder<'a> {
    cells: HashMap<[i64; 2], Vec<&'a Piece>>,
}

impl<'a> Finder<'a> {
    const CELL: f64 = 8.0;

    #[expect(clippy::cast_possible_truncation, reason = "a cell of the grid")]
    fn cell(v: f64) -> i64 {
        (v / Self::CELL).floor() as i64
    }

    /// The finder for the `pieces` inside the box `(low, high)`.
    fn new(pieces: &'a [Piece], (low, high): (P, P)) -> Self {
        let mut cells: HashMap<[i64; 2], Vec<&Piece>> = HashMap::new();
        for piece in pieces {
            let span = |k: usize| {
                let (lo, hi) = piece
                    .points
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                        (lo.min(p[k]), hi.max(p[k]))
                    });
                (lo.max(low[k]), hi.min(high[k]))
            };
            let (x, y) = (span(0), span(1));
            if x.0 > x.1 || y.0 > y.1 {
                continue;
            }
            for i in Self::cell(x.0)..=Self::cell(x.1) {
                for j in Self::cell(y.0)..=Self::cell(y.1) {
                    cells.entry([i, j]).or_default().push(piece);
                }
            }
        }
        Self { cells }
    }

    fn height(&self, p: P) -> Option<f64> {
        self.cells
            .get(&[Self::cell(p[0]), Self::cell(p[1])])?
            .iter()
            .find(|g| topo::contains(&g.points, p))
            .map(|g| g.plane.z(p))
    }
}

/// The distance of the stations of a drawing whose stretch for them is `wide` millimeters, and its
/// scale.
pub(crate) fn stations(length: f64, wide: f64) -> (f64, f64) {
    /// The room of the numbers of a station, in millimeters.
    const ROOM: f64 = 12.0;
    let scale = [
        50.0, 100.0, 200.0, 250.0, 500.0, 1000.0, 2000.0, 2500.0, 5000.0, 10_000.0,
    ]
    .into_iter()
    .find(|s| length * 1000.0 / s <= wide)
    .unwrap_or(20_000.0);
    let step = STEPS
        .into_iter()
        .find(|s| s * 1000.0 / scale >= ROOM)
        .unwrap_or(2000.0);
    (step, scale)
}

/// The multiples of `step` up to `length`, and the end when it is not next to one.
fn places(length: f64, step: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mut at = 0.0;
    while at < length - step * 0.6 {
        out.push(at);
        at += step;
    }
    out.push(length);
    out
}

fn across(
    bed: &road::Bed,
    at: f64,
    (before, after): (&Finder<'_>, &Finder<'_>),
) -> Option<Section> {
    let k = bed.along.windows(2).position(|w| at <= w[1] + 1.0e-9)?;
    let (from, to) = (*bed.along.get(k)?, *bed.along.get(k + 1)?);
    let t = ((at - from) / (to - from).max(1.0e-9)).clamp(0.0, 1.0);
    let (a, b) = (bed.stations.get(k)?.at, bed.stations.get(k + 1)?.at);
    let (u, l) = ([b[0] - a[0], b[1] - a[1]], (b[0] - a[0]).hypot(b[1] - a[1]));
    let middle = [a[0] + u[0] * t, a[1] + u[1] * t];
    let half = bed.road.half();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "at most the width of a road in parts of a quarter meter"
    )]
    let count = ((half + BESIDE) / SAMPLE).ceil() as i32;
    let points: Vec<[f64; 3]> = (-count..=count)
        .filter_map(|i| {
            let d = f64::from(i) * SAMPLE;
            let p = [middle[0] - u[1] / l * d, middle[1] + u[0] / l * d];
            Some([d, before.height(p)?, after.height(p)?])
        })
        .collect();
    // To the end of the banks and a little on.
    let reach = points
        .iter()
        .filter(|p| p[0].abs() <= half || (p[1] - p[2]).abs() > 0.01)
        .map(|p| p[0].abs())
        .fold(half, f64::max)
        + SHOWN;
    let points: Vec<[f64; 3]> = points.into_iter().filter(|p| p[0].abs() <= reach).collect();
    let area = |sign: f64| -> f64 {
        points
            .windows(2)
            .map(|w| {
                let up = |p: &[f64; 3]| ((p[2] - p[1]) * sign).max(0.0);
                f64::midpoint(up(&w[0]), up(&w[1])) * (w[1][0] - w[0][0])
            })
            .sum()
    };
    let (cut, fill) = (area(-1.0), area(1.0));
    Some(Section {
        at,
        points,
        cut,
        fill,
    })
}

/// The road `id` along its axis, with cross sections for a drawing with `wide` millimeters for
/// it. `None` for something else and away from the ground.
#[must_use]
pub fn profile(snapshot: &Snapshot, id: ObjectId, wide: f64) -> Option<Profile> {
    let object = spatial::get(snapshot, id)?;
    let (before, graded) = spatial::objects(snapshot, TERRAIN).iter().find_map(|t| {
        let before = topo::Terrain::from_values(&t.values)?.surface().ok()?;
        let graded = topo::graded(snapshot, t).ok()?;
        graded
            .beds
            .iter()
            .any(|(of, _)| *of == id)
            .then_some((before, graded))
    })?;
    let bed = graded
        .beds
        .iter()
        .find(|(of, _)| *of == id)
        .map(|(_, b)| b)?;
    let far = bed.road.half() + BESIDE;
    let bounds = bed.stations.iter().fold(
        ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
        |(lo, hi), s| {
            (
                [lo[0].min(s.at[0] - far), lo[1].min(s.at[1] - far)],
                [hi[0].max(s.at[0] + far), hi[1].max(s.at[1] + far)],
            )
        },
    );
    let old = Finder::new(&before, bounds);
    let new = Finder::new(&graded.pieces, bounds);
    let line: Vec<Station> = bed
        .stations
        .iter()
        .zip(&bed.z)
        .zip(&bed.along)
        .filter_map(|((s, z), at)| {
            Some(Station {
                at: *at,
                ground: old.height(s.at)?,
                road: *z,
            })
        })
        .collect();
    let length = bed.along.last().copied()?;
    let (step, _) = stations(length, wide);
    let sections = places(length, step)
        .into_iter()
        .take(MOST)
        .filter_map(|at| across(bed, at, (&old, &new)))
        .collect();
    let mut meetings: Vec<Meeting> = road::crossings(snapshot)
        .into_iter()
        .filter(|c| c.roads.contains(&id))
        .filter_map(|c| {
            let other = c.roads.into_iter().find(|r| *r != id)?;
            let name = spatial::get(snapshot, other)
                .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
                .unwrap_or_default();
            Some(Meeting {
                at: bed.way(c.center)?,
                name,
                height: new.height(c.center)?,
            })
        })
        .collect();
    meetings.sort_by(|a, b| a.at.total_cmp(&b.at));
    Some(Profile {
        name: types::text(&object.values, 0)
            .unwrap_or_default()
            .to_owned(),
        length,
        line,
        breaks: bed.breaks.clone(),
        meetings,
        sections,
        work: graded
            .earthwork
            .iter()
            .find(|(of, _)| *of == id)
            .map(|(_, w)| *w)
            .unwrap_or_default(),
    })
}

/// The room of the names of the rows, the height of a row, of a text and of the title, in
/// millimeters.
pub(crate) const FIRST: f64 = 34.0;
pub(crate) const ROW: f64 = 5.0;
pub(crate) const TEXT: f64 = 2.2;
pub(crate) const TITLE: f64 = 3.5;
/// The tallest long section, in millimeters.
pub(crate) const TALL: f64 = 80.0;

/// Texts of a drawing in one of the two languages.
#[derive(Clone, Copy)]
pub(crate) struct Words {
    pub(crate) turkish: bool,
}

impl Words {
    pub(crate) fn t(self, en: &'static str, tr: &'static str) -> &'static str {
        if self.turkish { tr } else { en }
    }

    pub(crate) fn number(self, v: f64, digits: usize) -> String {
        let text = format!("{v:.digits$}");
        // No minus before a zero.
        let zero = text
            .trim_start_matches('-')
            .chars()
            .all(|c| matches!(c, '0' | '.'));
        let text = if zero {
            text.trim_start_matches('-').to_owned()
        } else {
            text
        };
        if self.turkish {
            text.replace('.', ",")
        } else {
            text
        }
    }

    /// A place along the road as kilometers and meters.
    fn way(self, at: f64) -> String {
        let kilometers = (at / 1000.0 + 1.0e-9).floor();
        let rest = (at - kilometers * 1000.0).max(0.0);
        let meters = if (rest - rest.round()).abs() < 0.005 {
            format!("{rest:03.0}")
        } else {
            format!("{rest:06.2}")
        };
        let text = format!("{kilometers:.0}+{meters}");
        if self.turkish {
            text.replace('.', ",")
        } else {
            text
        }
    }
}

/// The long section with the rows of its numbers under it; the drawing grows down by it.
#[allow(clippy::too_many_lines, reason = "one drawing from top to bottom")]
fn long_section(out: &mut Drawn, p: &Profile, wide: f64, w: Words) {
    let (step, scale) = stations(p.length, wide);
    let (low, high) = p
        .line
        .iter()
        .flat_map(|s| [s.ground, s.road])
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| {
            (lo.min(z), hi.max(z))
        });
    if !low.is_finite() || !high.is_finite() {
        return;
    }
    let base = low.floor() - 1.0;
    let upright = [10.0, 5.0, 2.0, 1.0]
        .into_iter()
        .map(|times| scale / times)
        .find(|s| (high - base) * 1000.0 / s <= TALL)
        .unwrap_or(scale * 2.0);
    out.texts.push((
        [0.0, -out.height - 2.0],
        Side::Left,
        format!(
            "{}  1:{scale:.0} / 1:{upright:.0}",
            w.t("Long section", "Boykesit")
        ),
        TEXT * 1.2,
    ));
    // Room above for the names of the roads it meets.
    let floor = -out.height - 12.0 - (high - base) * 1000.0 / upright;
    let x = |at: f64| FIRST + at * 1000.0 / scale;
    let y = |z: f64| floor + (z - base) * 1000.0 / upright;
    let end = x(p.length);
    out.lines.push((vec![[FIRST, floor], [end, floor]], 0.25));
    out.texts
        .push(([FIRST - 1.5, floor], Side::Right, w.number(base, 2), TEXT));
    for (weight, of) in [(0.13, 0), (0.5, 1)] {
        let line = p
            .line
            .iter()
            .map(|s| [x(s.at), y(if of == 0 { s.ground } else { s.road })])
            .collect();
        out.lines.push((line, weight));
    }
    for m in &p.meetings {
        let top = y(m.height) + 6.0;
        out.lines
            .push((vec![[x(m.at), y(m.height)], [x(m.at), top]], 0.18));
        out.texts.push((
            [x(m.at), top + 1.8],
            Side::Middle,
            format!("{}  {}", m.name, w.number(m.height, 2)),
            TEXT,
        ));
    }
    let mut rows: Vec<(&str, Vec<(f64, String)>)> = Vec::new();
    let at_line = |at: f64, of: fn(&Station) -> f64| -> f64 {
        let k = p.line.partition_point(|s| s.at < at);
        let (Some(b), Some(a)) = (
            p.line.get(k).or(p.line.last()),
            p.line.get(k.saturating_sub(1)),
        ) else {
            return 0.0;
        };
        let t = ((at - a.at) / (b.at - a.at).max(1.0e-9)).clamp(0.0, 1.0);
        of(a) + (of(b) - of(a)) * t
    };
    let at = places(p.length, step);
    for s in &at {
        out.lines.push((
            vec![[x(*s), floor], [x(*s), y(at_line(*s, |s| s.road))]],
            0.09,
        ));
    }
    let row = |of: &dyn Fn(f64) -> String| -> Vec<(f64, String)> {
        at.iter().map(|s| (x(*s), of(*s))).collect()
    };
    rows.push((w.t("Station", "Kilometre"), row(&|s| w.way(s))));
    rows.push((
        w.t("Ground", "Doğal zemin kotu"),
        row(&|s| w.number(at_line(s, |s| s.ground), 2)),
    ));
    rows.push((
        w.t("Road", "Yol kotu"),
        row(&|s| w.number(at_line(s, |s| s.road), 2)),
    ));
    rows.push((
        w.t("Cut (−) or fill (+)", "Kazı (−) / dolgu (+)"),
        row(&|s| w.number(at_line(s, |s| s.road - s.ground), 2)),
    ));
    if p.breaks.len() > 1 {
        let slopes = p
            .breaks
            .windows(2)
            .filter(|b| (b[1].at - b[0].at) * 1000.0 / scale > 14.0)
            .map(|b| {
                let run = b[1].at - b[0].at;
                let slope = w.number((b[1].z - b[0].z) / run.max(1.0e-9) * 100.0, 2);
                let slope = if w.turkish {
                    format!("%{slope}")
                } else {
                    format!("{slope}%")
                };
                (
                    x(f64::midpoint(b[0].at, b[1].at)),
                    format!("{slope} / {} m", w.number(run, 1)),
                )
            })
            .collect();
        rows.push((w.t("Slope and length", "Eğim ve boy"), slopes));
        let curves: Vec<(f64, String)> = p
            .breaks
            .windows(3)
            .filter(|b| b[1].half > 0.0)
            .map(|b| {
                let slope = |a: &Break, b: &Break| (b.z - a.z) / (b.at - a.at).max(1.0e-9);
                let turn = (slope(&b[1], &b[2]) - slope(&b[0], &b[1]))
                    .abs()
                    .max(1.0e-9);
                let radius = 2.0 * b[1].half / turn;
                (
                    x(b[1].at),
                    format!(
                        "R {} L {}",
                        w.number(radius, 0),
                        w.number(b[1].half * 2.0, 1)
                    ),
                )
            })
            .collect();
        if !curves.is_empty() {
            rows.push((w.t("Vertical curves", "Düşey kurba"), curves));
        }
    }
    let mut top = floor;
    for (name, texts) in rows {
        let middle = top - ROW / 2.0;
        out.texts
            .push(([1.0, middle], Side::Left, name.to_owned(), TEXT));
        out.texts.extend(
            texts
                .into_iter()
                .map(|(x, t)| ([x, middle], Side::Middle, t, TEXT)),
        );
        top -= ROW;
        out.lines.push((vec![[0.0, top], [end, top]], 0.09));
    }
    out.lines.push((vec![[FIRST, floor], [FIRST, top]], 0.13));
    out.height = -top + 4.0;
}

/// The cross sections in rows under the long section.
fn cross_sections(out: &mut Drawn, p: &Profile, w: Words) {
    const GAP: f64 = 6.0;
    let reach = p
        .sections
        .iter()
        .flat_map(|s| &s.points)
        .map(|p| p[0].abs())
        .fold(0.0, f64::max);
    if reach <= 0.0 {
        return;
    }
    let scale = [50.0, 100.0, 200.0, 250.0]
        .into_iter()
        .find(|s| 2.0 * reach * 1000.0 / s <= 90.0)
        .unwrap_or(500.0);
    let cell = 2.0 * reach * 1000.0 / scale + GAP;
    let title = format!("{}  1:{scale:.0}", w.t("Cross sections", "Enkesitler"));
    out.texts
        .push(([0.0, -out.height - 2.0], Side::Left, title, TEXT * 1.2));
    out.height += 6.0;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a count of drawings on a sheet"
    )]
    let per_row = ((out.width / cell).floor() as usize).max(1);
    for row in p.sections.chunks(per_row) {
        let span = |s: &Section| {
            s.points
                .iter()
                .flat_map(|p| [p[1], p[2]])
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| {
                    (lo.min(z), hi.max(z))
                })
        };
        let tall = row
            .iter()
            .map(span)
            .map(|(lo, hi)| (hi - lo) * 1000.0 / scale)
            .fold(0.0, f64::max);
        let floor = -out.height - tall - 3.0;
        for (k, section) in row.iter().enumerate() {
            let (low, _) = span(section);
            let middle = cell * (f64::from(u32::try_from(k).unwrap_or(u32::MAX)) + 0.5);
            for (weight, of) in [(0.13, 1), (0.35, 2)] {
                let line: Vec<P> = section
                    .points
                    .iter()
                    // The left of the road is on the left of the drawing.
                    .map(|p| {
                        [
                            middle - p[0] * 1000.0 / scale,
                            floor + (p[of] - low) * 1000.0 / scale,
                        ]
                    })
                    .collect();
                if line.len() > 1 {
                    out.lines.push((line, weight));
                }
            }
            let road = section
                .points
                .iter()
                .min_by(|a, b| a[0].abs().total_cmp(&b[0].abs()))
                .map_or(0.0, |p| p[2]);
            let texts = [
                format!("{}   {}", w.way(section.at), w.number(road, 2)),
                format!(
                    "{} {} m²   {} {} m²",
                    w.t("Cut", "Kazı"),
                    w.number(section.cut, 2),
                    w.t("Fill", "Dolgu"),
                    w.number(section.fill, 2)
                ),
            ];
            for (at, text) in [2.5, 5.9].into_iter().zip(texts) {
                out.texts
                    .push(([middle, floor - at], Side::Middle, text, TEXT));
            }
        }
        out.height = -floor + 11.0;
    }
}

/// The sections of the road `id` in `language`, not wider than [`width`] says for `size`. Without
/// a road on the ground it has its title only.
#[must_use]
pub fn drawing(snapshot: &Snapshot, id: ObjectId, size: f64, language: &str) -> Drawn {
    let w = Words {
        turkish: turkish(language),
    };
    let mut out = Drawn {
        width: width(size),
        height: TITLE * 2.0,
        ..Drawn::default()
    };
    // Half a number stands past the last station.
    let wide = out.width - FIRST - 8.0;
    let Some(p) = profile(snapshot, id, wide) else {
        out.texts.push((
            [0.0, -TITLE],
            Side::Left,
            w.t("Road without ground", "Arazisi olmayan yol").to_owned(),
            TITLE,
        ));
        return out;
    };
    let title = format!(
        "{}   {} {} m³   {} {} m³",
        p.name,
        w.t("Cut", "Kazı"),
        w.number(p.work.cut, 1),
        w.t("Fill", "Dolgu"),
        w.number(p.work.fill, 1)
    );
    out.texts.push(([0.0, -TITLE], Side::Left, title, TITLE));
    long_section(&mut out, &p, wide, w);
    cross_sections(&mut out, &p, w);
    out
}
