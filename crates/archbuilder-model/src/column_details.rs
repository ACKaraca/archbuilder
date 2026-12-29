//! The setting out of the columns as a drawing on a sheet: a table with a column for the columns
//! that are alike and a row for each storey. Every field draws the section with its bars and ties
//! to scale, the grid lines it stands at, and how far its faces lie from them. It is worked out
//! when the sheet is drawn and never stored.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};

use crate::datum::Grid;
use crate::defaults::turkish;
use crate::rebar::{self, BarLayout, Rebar};
use crate::structural::{self, Column};
use crate::types::{COLUMN, GRID, REBAR};
use crate::{spatial, types};

type P = [f64; 2];

/// The widest table, in millimeters, when none is asked for; more columns go on below.
pub const DEFAULT_WIDTH: f64 = 380.0;
const NARROWEST: f64 = 120.0;
/// The room of the first column, around a section and under it for its texts, in millimeters.
const FIRST: f64 = 24.0;
const AROUND: f64 = 13.0;
const BELOW: f64 = 13.0;
/// The height of a line of text and of a title, in millimeters.
const TEXT: f64 = 2.2;
const TITLE: f64 = 3.5;
const LINE: f64 = 3.4;
/// The most columns that are drawn, and the most names of alike ones that are written.
const MOST: usize = 2000;
const NAMED: usize = 12;
/// Columns whose centers are this close in plan, in meters, stand on each other; a grid line
/// farther than the second one is not that of a column.
const SAME_PLACE: f64 = 0.3;
const GRID_REACH: f64 = 3.0;

/// Where a text stands from its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// To the right of it.
    Left,
    /// Around it.
    Middle,
    /// To the left of it.
    Right,
}

/// The drawing with its top left corner at the origin, in millimeters.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawn {
    /// The texts with the place of their middle line and their height.
    pub texts: Vec<(P, Side, String, f64)>,
    /// The lines with their weight.
    pub lines: Vec<(Vec<P>, f64)>,
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

/// A grid line at a section: its label, its direction and how far the section reaches to the
/// right and to the left of it, in millimeters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Axis {
    label: String,
    direction: [i64; 2],
    /// From the center of the section to the line, along its left normal.
    offset: i64,
    faces: [i64; 2],
}

/// What a field shows; columns with the same fields in every storey are drawn once.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Field {
    section: String,
    /// The outlines of the section around its center, in tenths of a millimeter.
    outlines: Vec<Vec<[i64; 2]>>,
    axes: Vec<Axis>,
    bars: Vec<([i64; 2], i64)>,
    ties: Vec<Vec<[i64; 2]>>,
    notes: Vec<String>,
}

#[allow(clippy::cast_possible_truncation, reason = "sizes of a few meters")]
fn tenths(v: f64) -> i64 {
    (v * 10_000.0).round() as i64
}

#[allow(clippy::cast_precision_loss, reason = "sizes of a few meters")]
fn meters(v: i64) -> f64 {
    v as f64 / 10_000.0
}

/// The two grid lines of a column with the center `c`: the closest one, and the closest that
/// crosses it.
fn axes(grids: &[(String, Vec<P>)], c: P, outline: &[P]) -> Vec<Axis> {
    let mut near: Vec<(f64, &str, P, f64)> = grids
        .iter()
        .filter_map(|(label, line)| {
            line.windows(2)
                .filter_map(|s| {
                    let (a, b) = (s[0], s[1]);
                    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
                    if length < 1.0e-6 {
                        return None;
                    }
                    let d = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
                    // One sense for lines drawn either way: upward, or to the right.
                    let d = if d[1] < -1.0e-9 || (d[1].abs() <= 1.0e-9 && d[0] < 0.0) {
                        [-d[0], -d[1]]
                    } else {
                        d
                    };
                    // How far the line lies from the center along its left normal.
                    let off = (a[0] - c[0]) * -d[1] + (a[1] - c[1]) * d[0];
                    let gap = crate::join::segment_distance(c, a, b);
                    (gap <= GRID_REACH).then_some((gap, label.as_str(), d, off))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
        })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
    let mut out: Vec<Axis> = Vec::new();
    let mut first: Option<P> = None;
    for (_, label, d, off) in near {
        if first.is_some_and(|f| (f[0] * d[1] - f[1] * d[0]).abs() < 0.5) {
            continue;
        }
        let across = |p: &P| (p[0] - c[0]) * -d[1] + (p[1] - c[1]) * d[0] - off;
        let (low, high) = outline
            .iter()
            .map(across)
            .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
        out.push(Axis {
            label: label.to_owned(),
            direction: [tenths(d[0]), tenths(d[1])],
            offset: tenths(off),
            faces: [tenths(-low), tenths(high)],
        });
        if first.replace(d).is_some() {
            break;
        }
    }
    out
}

/// The bars and ties of the column `id` at half its height, around its center `c`, and what its
/// sets are called.
fn reinforcement(
    snapshot: &Snapshot,
    sets: &[(Rebar, std::sync::Arc<Object>)],
    c: P,
    middle: f64,
    field: &mut Field,
) {
    let around = |x: f64, y: f64| [tenths(x - c[0]), tenths(y - c[1])];
    let mm = |v: f64| (v * 1000.0).round();
    for (set, object) in sets {
        let bars = rebar::bars(snapshot, object);
        if set.layout == BarLayout::Ties {
            let height = |b: &rebar::Bar| {
                let n = f64::from(u32::try_from(b.path.len()).unwrap_or(1).max(1));
                b.path.iter().map(|p| p.z).sum::<f64>() / n
            };
            let tie = bars.iter().min_by(|a, b| {
                (height(a) - middle)
                    .abs()
                    .total_cmp(&(height(b) - middle).abs())
            });
            // A winding bar is drawn as its first turn.
            field
                .ties
                .extend(tie.map(|t| t.path.iter().take(17).map(|p| around(p.x, p.y)).collect()));
            let cm = |v: f64| (v * 100.0).round();
            let ends = if set.end_length > 0.0 && (set.end_spacing - set.spacing).abs() > 1.0e-9 {
                format!("/{}", cm(set.end_spacing))
            } else {
                String::new()
            };
            field
                .notes
                .push(format!("ø{}{ends}/{}", mm(set.diameter), cm(set.spacing)));
        } else if set.layout == BarLayout::Longitudinal {
            let mut at: Vec<[i64; 2]> = bars
                .iter()
                .filter_map(|b| {
                    b.path.windows(2).find_map(|s| {
                        let (p, q) = (s[0], s[1]);
                        let (low, high) = (p.z.min(q.z), p.z.max(q.z));
                        if high - low < 1.0e-6 || middle < low || middle > high {
                            return None;
                        }
                        let t = (middle - p.z) / (q.z - p.z);
                        Some(around(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t))
                    })
                })
                .collect();
            at.sort_unstable();
            at.dedup();
            field
                .notes
                .insert(0, format!("{}ø{}", at.len(), mm(set.diameter)));
            let size = tenths(set.diameter);
            field.bars.extend(at.into_iter().map(|p| (p, size)));
        }
    }
}

/// Columns that stand on each other: where the lowest stands, its name, and the field of each
/// storey by its number from below.
struct Stack {
    at: P,
    place: String,
    fields: BTreeMap<usize, Field>,
}

fn stacks(snapshot: &Snapshot, storeys: &[(ObjectId, String, f64)]) -> Vec<Stack> {
    let mut sets: BTreeMap<ObjectId, Vec<(Rebar, std::sync::Arc<Object>)>> = BTreeMap::new();
    for object in spatial::objects(snapshot, REBAR) {
        if let Some(set) = Rebar::from_values(&object.values) {
            sets.entry(set.host).or_default().push((set, object));
        }
    }
    let grids: Vec<(String, Vec<P>)> = spatial::objects(snapshot, GRID)
        .iter()
        .filter_map(|o| Grid::from_values(&o.values))
        .map(|g| (g.label.clone(), g.polyline()))
        .collect();
    let mut out: Vec<Stack> = Vec::new();
    for (row, (storey, _, level)) in storeys.iter().enumerate() {
        for object in spatial::children(snapshot, COLUMN, *storey) {
            let Some(c) = Column::from_values(&object.values) else {
                continue;
            };
            let (Some(section), Some((base, top))) = (
                structural::section(snapshot, c.section),
                c.span(snapshot, *level),
            ) else {
                continue;
            };
            let center = c.center(&section);
            let loops = c.plan_loops(&section);
            let outer = loops.first().cloned().unwrap_or_default();
            let mut field = Field {
                section: section.name.clone(),
                outlines: loops
                    .iter()
                    .map(|l| {
                        l.iter()
                            .map(|p| [tenths(p[0] - center[0]), tenths(p[1] - center[1])])
                            .collect()
                    })
                    .collect(),
                axes: axes(&grids, center, &outer),
                bars: Vec::new(),
                ties: Vec::new(),
                notes: Vec::new(),
            };
            let own = sets.get(&object.id).map_or(&[][..], Vec::as_slice);
            reinforcement(snapshot, own, center, f64::midpoint(base, top), &mut field);
            let same = |s: &&mut Stack| {
                (s.at[0] - center[0]).hypot(s.at[1] - center[1]) < SAME_PLACE
                    && !s.fields.contains_key(&row)
            };
            if let Some(stack) = out.iter_mut().find(same) {
                stack.fields.insert(row, field);
                continue;
            }
            if out.len() >= MOST {
                return out;
            }
            let mut labels: Vec<&str> = field.axes.iter().map(|a| a.label.as_str()).collect();
            labels.sort_unstable();
            let place = if labels.len() == 2 {
                labels.join("-")
            } else {
                types::text(&object.values, 0)
                    .unwrap_or_default()
                    .to_owned()
            };
            out.push(Stack {
                at: center,
                place,
                fields: BTreeMap::from([(row, field)]),
            });
        }
    }
    out
}

/// The width of a table for the size of its item.
#[must_use]
pub fn width(size: f64) -> f64 {
    if size > 0.0 {
        size.max(NARROWEST)
    } else {
        DEFAULT_WIDTH
    }
}

/// The key that tells alike stacks: their fields without the labels of the grid lines.
fn key(stack: &Stack) -> Vec<(usize, Field)> {
    let mut out: Vec<(usize, Field)> = stack.fields.clone().into_iter().collect();
    for (_, field) in &mut out {
        for axis in &mut field.axes {
            axis.label.clear();
        }
    }
    out
}

/// The table of the columns of `snapshot` in `language`, not wider than [`width`] says for `size`.
/// Without a column it has its title only.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one drawing from top to bottom")]
pub fn table(snapshot: &Snapshot, size: f64, language: &str) -> Drawn {
    let turkish = turkish(language);
    let t = |en: &'static str, tr: &'static str| if turkish { tr } else { en };
    let mut storeys: Vec<(ObjectId, String, f64)> = spatial::objects(snapshot, types::STOREY)
        .iter()
        .map(|s| {
            let name = types::text(&s.values, 0).unwrap_or_default().to_owned();
            (s.id, name, spatial::storey_elevation(snapshot, s))
        })
        .collect();
    storeys.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
    let mut groups: BTreeMap<Vec<(usize, Field)>, Vec<Stack>> = BTreeMap::new();
    for stack in stacks(snapshot, &storeys) {
        groups.entry(key(&stack)).or_default().push(stack);
    }
    let mut groups: Vec<Vec<Stack>> = groups.into_values().collect();
    for g in &mut groups {
        g.sort_by(|a, b| a.place.cmp(&b.place));
    }
    groups.sort_by(|a, b| a[0].place.cmp(&b[0].place));
    let rows: Vec<usize> = (0..storeys.len())
        .rev()
        .filter(|r| groups.iter().any(|g| g[0].fields.contains_key(r)))
        .collect();
    // The largest section says the scale: it stays within 4 to 5 cm on paper.
    let reach = groups
        .iter()
        .flat_map(|g| g[0].fields.values())
        .flat_map(|f| f.outlines.iter().flatten().flatten())
        .map(|v| meters(v.abs()))
        .fold(0.0, f64::max);
    let scale = [20.0, 25.0, 50.0, 100.0, 200.0]
        .into_iter()
        .find(|s| 2.0 * reach * 1000.0 / s <= 45.0)
        .unwrap_or(500.0);
    let title = format!(
        "{}  1:{scale}",
        t("Setting out of columns", "Kolon aplikasyon çizelgesi")
    );
    let mut out = Drawn {
        width: width(size),
        height: LINE * 2.0,
        ..Drawn::default()
    };
    out.texts.push(([0.0, -TITLE], Side::Left, title, TITLE));
    if groups.is_empty() {
        return out;
    }
    let drawn = 2.0 * reach * 1000.0 / scale;
    let cell = [drawn + 2.0 * AROUND, drawn + 2.0 * AROUND + BELOW];
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a count of columns on a sheet"
    )]
    let per_band = (((out.width - FIRST) / cell[0]).floor() as usize).max(1);
    let count = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    out.width = FIRST + cell[0] * count(per_band.min(groups.len()));
    for band in groups.chunks(per_band) {
        // As many lines for the places as the longest list takes.
        let heads: Vec<Vec<String>> = band
            .iter()
            .map(|g| places(g, cell[0], t("more", "daha")))
            .collect();
        let lines = heads.iter().map(Vec::len).max().unwrap_or(1);
        let head = LINE * (count(lines) + 0.6);
        let top = -out.height;
        let right = FIRST + cell[0] * count(band.len());
        let mut y = top;
        out.lines.push((vec![[0.0, y], [right, y]], 0.25));
        for (k, texts) in heads.into_iter().enumerate() {
            let x = FIRST + cell[0] * (count(k) + 0.5);
            for (n, text) in texts.into_iter().enumerate() {
                let at = [x, y - LINE * (count(n) + 0.8)];
                out.texts.push((at, Side::Middle, text, TEXT));
            }
        }
        y -= head;
        for row in &rows {
            out.lines.push((vec![[0.0, y], [right, y]], 0.13));
            if let Some((_, name, level)) = storeys.get(*row) {
                let level = format!("{level:+.2}");
                let level = if turkish {
                    level.replace('.', ",")
                } else {
                    level
                };
                for (n, text) in [name.clone(), level].into_iter().enumerate() {
                    let at = [1.5, y - LINE * (count(n) + 0.8)];
                    out.texts.push((at, Side::Left, text, TEXT));
                }
            }
            for (k, group) in band.iter().enumerate() {
                if let Some(field) = group[0].fields.get(row) {
                    let middle = [FIRST + cell[0] * (count(k) + 0.5), y - AROUND - drawn / 2.0];
                    // The labels are written where the group has one column only.
                    draw(&mut out, field, middle, (scale, drawn), group.len() == 1);
                }
            }
            y -= cell[1];
        }
        out.lines.push((vec![[0.0, y], [right, y]], 0.25));
        for k in 0..=band.len() + 1 {
            let x = if k == 0 {
                0.0
            } else {
                FIRST + cell[0] * count(k - 1)
            };
            out.lines.push((vec![[x, top], [x, y]], 0.13));
        }
        out.height = -y + LINE * 1.5;
    }
    out.height -= LINE * 1.5;
    out
}

/// The places of the columns of a group in lines of a field `wide` millimeters wide.
fn places(group: &[Stack], wide: f64, more: &str) -> Vec<String> {
    // A letter is about two thirds of its height wide.
    let mut lines: Vec<String> = vec![String::new()];
    let mut names: Vec<String> = group.iter().take(NAMED).map(|s| s.place.clone()).collect();
    if group.len() > NAMED {
        names.push(format!("+{} {more}", group.len() - NAMED));
    }
    let last = names.len().saturating_sub(1);
    for (k, name) in names.into_iter().enumerate() {
        let name = if k < last { format!("{name}, ") } else { name };
        let letters = lines.last().map_or(0, |l| l.chars().count()) + name.chars().count();
        let fits = f64::from(u32::try_from(letters).unwrap_or(u32::MAX)) * TEXT * 0.7 < wide - 2.0;
        match lines.last_mut() {
            Some(line) if fits || line.is_empty() => line.push_str(&name),
            _ => lines.push(name),
        }
    }
    lines
}

/// Draws `field` with its center at `middle`; `size` is the scale and the size of the largest
/// section on paper.
fn draw(out: &mut Drawn, field: &Field, middle: P, (scale, drawn): (f64, f64), labels: bool) {
    let paper = |p: &[i64; 2]| {
        [
            middle[0] + meters(p[0]) * 1000.0 / scale,
            middle[1] + meters(p[1]) * 1000.0 / scale,
        ]
    };
    for outline in &field.outlines {
        let ring: Vec<P> = outline.iter().chain(outline.first()).map(paper).collect();
        out.lines.push((ring, 0.35));
    }
    for tie in &field.ties {
        out.lines.push((tie.iter().map(paper).collect(), 0.18));
    }
    for (at, diameter) in &field.bars {
        // A square as large as the bar, large enough to be seen.
        let size = (meters(*diameter) * 1000.0 / scale).max(0.5);
        let [x, y] = paper(at);
        out.lines
            .push((vec![[x - size / 2.0, y], [x + size / 2.0, y]], size));
    }
    let centimeters = |v: i64| {
        let text = format!("{:.1}", meters(v) * 100.0);
        text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
    };
    let reach = drawn / 2.0 + 4.0;
    for axis in &field.axes {
        let d = axis.direction.map(meters);
        let n = [-d[1], d[0]];
        let off = meters(axis.offset) * 1000.0 / scale;
        let on = |along: f64, across: f64| {
            [
                middle[0] + d[0] * along + n[0] * (off + across),
                middle[1] + d[1] * along + n[1] * (off + across),
            ]
        };
        out.lines
            .push((vec![on(-reach, 0.0), on(reach, 0.0)], 0.13));
        if labels {
            out.texts.push((
                on(reach + 2.0, 0.0),
                Side::Middle,
                axis.label.clone(),
                TEXT * 1.2,
            ));
        }
        // How far the faces are, at the other end on either side of the line.
        for (across, value) in [(-4.0, axis.faces[0]), (4.0, axis.faces[1])] {
            out.texts.push((
                on(-reach - 1.0, across),
                Side::Middle,
                centimeters(value),
                TEXT,
            ));
        }
    }
    let foot = middle[1] - drawn / 2.0 - AROUND;
    for (k, text) in (0_u8..).zip(std::iter::once(&field.section).chain(&field.notes).take(3)) {
        let at = [middle[0], foot - LINE * (f64::from(k) + 0.3)];
        out.texts.push((at, Side::Middle, text.clone(), TEXT));
    }
}
