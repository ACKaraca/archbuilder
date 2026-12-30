//! The long sections of the waste and rain pipes in the ground, as numbers and as a drawing on a
//! sheet: the ground, the pipes with their falls, and the manholes with their covers and bottoms.
//! They are worked out from the pipes and never stored.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::column_details::{Drawn, Side, width};
use crate::defaults::turkish;
use crate::family::loaded;
use crate::road_profile::{FIRST, ROW, TALL, TEXT, TITLE, Words, stations};
use crate::run::{self, Class};
use crate::{drainage, site_region};

type P = [f64; 2];

/// Ends of pipes this close are one place, in meters.
const SAME: f64 = 0.02;
/// How far apart the ground is read along a pipe, in meters.
const SAMPLE: f64 = 1.0;
/// The most stretches of pipe and the most sections.
const MOST: usize = 2000;
const SECTIONS: usize = 40;

/// A place where pipes meet or end.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The manhole there.
    pub manhole: Option<ObjectId>,
    /// Its name; empty without a manhole or a name.
    pub name: String,
    /// Its middle in plan.
    pub at: P,
    /// Its width along the section.
    pub wide: f64,
    /// The ground at it, or the cover of the manhole.
    pub top: f64,
    /// The bottom of the manhole.
    pub bottom: f64,
}

/// A stretch of pipe between two places of a section.
#[derive(Debug, Clone, PartialEq)]
pub struct Stretch {
    /// The pipe.
    pub run: ObjectId,
    /// Its ends in plan, first where the water comes in.
    pub ends: [P; 2],
    /// Its length in plan.
    pub length: f64,
    /// The level of its middle line where the water comes in and where it leaves.
    pub levels: [f64; 2],
    /// Its diameter.
    pub diameter: f64,
    /// Its flow, in litres per second.
    pub flow: f64,
    /// The ground along it: the way from its start and the height.
    pub ground: Vec<[f64; 2]>,
}

impl Stretch {
    /// How far it falls for each meter; negative when it rises.
    #[must_use]
    pub fn fall(&self) -> f64 {
        (self.levels[0] - self.levels[1]) / self.length.max(1.0e-9)
    }
}

/// Another drain that crosses a section.
#[derive(Debug, Clone, PartialEq)]
pub struct Crossing {
    /// The other pipe.
    pub run: ObjectId,
    /// What it carries.
    pub class: Class,
    /// How far along the section.
    pub way: f64,
    /// The level of its middle line there.
    pub level: f64,
    /// Its diameter.
    pub diameter: f64,
    /// The free height between the two pipes; negative when they run into each other.
    pub gap: f64,
}

/// The pipes one after the other from the farthest manhole down.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// Rain or waste.
    pub class: Class,
    /// The places; one more than there are stretches.
    pub nodes: Vec<Node>,
    /// The pipes between them.
    pub stretches: Vec<Stretch>,
    /// The drains that cross them.
    pub crossings: Vec<Crossing>,
}

impl Section {
    /// Its length in plan.
    #[must_use]
    pub fn length(&self) -> f64 {
        self.stretches.iter().map(|s| s.length).sum()
    }

    /// The least height of ground over the pipes.
    #[must_use]
    pub fn cover(&self) -> f64 {
        self.stretches
            .iter()
            .flat_map(|s| {
                s.ground.iter().map(|g| {
                    let level = s.levels[0] - s.fall() * g[0];
                    g[1] - level - s.diameter / 2.0
                })
            })
            .fold(f64::INFINITY, f64::min)
    }
}

fn apart(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The manholes of the project.
#[must_use]
pub fn manholes(snapshot: &Snapshot) -> Vec<Node> {
    loaded::components(snapshot)
        .iter()
        .filter_map(|c| {
            let resolved = loaded::resolve(snapshot, c).ok()?;
            let header = &resolved.definition.header;
            if !header.ifc_type.eq_ignore_ascii_case("MANHOLE") {
                return None;
            }
            let (corners, (from, to)) = loaded::standing(snapshot, c)?;
            let (low, high) = corners.iter().fold(
                ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
                |(lo, hi), p| {
                    (
                        [lo[0].min(p[0]), lo[1].min(p[1])],
                        [hi[0].max(p[0]), hi[1].max(p[1])],
                    )
                },
            );
            let at = [
                f64::midpoint(low[0], high[0]),
                f64::midpoint(low[1], high[1]),
            ];
            let storey = crate::spatial::get(snapshot, c.storey?)?;
            let level = crate::spatial::storey_elevation(snapshot, &storey);
            at.iter().all(|v| v.is_finite()).then(|| Node {
                manhole: Some(c.id),
                name: c.name.clone(),
                at,
                wide: (high[0] - low[0]).min(high[1] - low[1]),
                top: level + to,
                bottom: level + from,
            })
        })
        .collect()
}

/// A stretch between the places `ends`, the higher one first.
struct Link {
    ends: [usize; 2],
    stretch: Stretch,
}

/// The way down from `start` over the links not yet `used`.
fn down(links: &[Link], used: &BTreeSet<usize>, start: usize) -> Vec<usize> {
    let mut way = Vec::new();
    let mut seen = BTreeSet::from([start]);
    let mut at = start;
    // Of two pipes that leave a place the lower one goes on.
    while let Some((k, link)) = links
        .iter()
        .enumerate()
        .filter(|(k, l)| l.ends[0] == at && !used.contains(k) && !seen.contains(&l.ends[1]))
        .min_by(|a, b| a.1.stretch.levels[0].total_cmp(&b.1.stretch.levels[0]))
    {
        way.push(k);
        at = link.ends[1];
        seen.insert(at);
    }
    way
}

/// The sections of the pipes in the ground: for each kind of water the longest way first, then
/// what comes in from the side. Only stretches between manholes count.
#[must_use]
pub fn sections(snapshot: &Snapshot) -> Vec<Section> {
    let holes = manholes(snapshot);
    if holes.len() < 2 {
        return Vec::new();
    }
    let ground = site_region::ground(snapshot);
    let height = |p: P| site_region::height(&ground, p);
    let (carried, _) = drainage::drains(snapshot);
    let runs = run::all(snapshot);
    let mut out = Vec::new();
    let mut all: Vec<(Class, Stretch)> = Vec::new();
    for class in [Class::Soil, Class::Rain] {
        let mut nodes = holes.clone();
        let mut links: Vec<Link> = Vec::new();
        for r in runs
            .iter()
            .filter(|r| r.system.as_ref().is_some_and(|s| s.class == class))
        {
            let flow = carried
                .iter()
                .find(|d| d.run == r.id)
                .map_or(0.0, |d| d.flow);
            for w in r.world_path().windows(2) {
                let (a, b) = if w[0][2] >= w[1][2] {
                    (w[0], w[1])
                } else {
                    (w[1], w[0])
                };
                let (pa, pb) = ([a[0], a[1]], [b[0], b[1]]);
                let length = apart(pa, pb);
                if length < 0.3 || a[2] > height(pa) || links.len() >= MOST {
                    continue;
                }
                let ends = [(pa, a[2]), (pb, b[2])].map(|(p, z)| node(&mut nodes, p, z, &height));
                if ends[0] == ends[1] {
                    continue;
                }
                let mut at = 0.0;
                let mut line = Vec::new();
                while at < length {
                    let k = at / length;
                    line.push([
                        at,
                        height([pa[0] + (pb[0] - pa[0]) * k, pa[1] + (pb[1] - pa[1]) * k]),
                    ]);
                    at += SAMPLE.max(length / 200.0);
                }
                line.push([length, height(pb)]);
                links.push(Link {
                    ends,
                    stretch: Stretch {
                        run: r.id,
                        ends: [pa, pb],
                        length,
                        levels: [a[2], b[2]],
                        diameter: r.run.diameter,
                        flow,
                        ground: line,
                    },
                });
            }
        }
        chains(class, &nodes, &links, &mut out);
        all.extend(links.into_iter().map(|l| (class, l.stretch)));
    }
    for section in &mut out {
        section.crossings = crossings(section, &all);
    }
    out
}

/// The drains of `all` that cross `section` in plan away from its places.
fn crossings(section: &Section, all: &[(Class, Stretch)]) -> Vec<Crossing> {
    let mut out = Vec::new();
    let mut from = 0.0;
    for s in &section.stretches {
        let ([a, b], d) = (s.ends, s.length);
        let along = [(b[0] - a[0]) / d, (b[1] - a[1]) / d];
        for (class, other) in all {
            let [p, q] = other.ends;
            let side = |p: P| along[0] * (p[1] - a[1]) - along[1] * (p[0] - a[0]);
            let (l, r) = (side(p), side(q));
            if l * r >= 0.0 {
                continue;
            }
            let t = l / (l - r);
            let at = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
            let way = along[0] * (at[0] - a[0]) + along[1] * (at[1] - a[1]);
            // Pipes of one manhole meet in it.
            if way <= 0.05 || way >= d - 0.05 {
                continue;
            }
            let level = other.levels[0] - other.fall() * t * other.length;
            let own = s.levels[0] - s.fall() * way;
            out.push(Crossing {
                run: other.run,
                class: *class,
                way: from + way,
                level,
                diameter: other.diameter,
                gap: (level - own).abs() - (s.diameter + other.diameter) / 2.0,
            });
        }
        from += d;
    }
    out
}

/// The place of the end `p` of a pipe at `z`: a manhole it reaches, another end, or a new one.
fn node(nodes: &mut Vec<Node>, p: P, z: f64, height: &dyn Fn(P) -> f64) -> usize {
    let found = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            let near = apart(n.at, p);
            if n.manhole.is_some() {
                near <= n.wide / 2.0 + 0.1 && z > n.bottom - 0.1 && z < n.top
            } else {
                near <= SAME && (n.bottom - z).abs() <= SAME
            }
        })
        .min_by(|a, b| apart(a.1.at, p).total_cmp(&apart(b.1.at, p)))
        .map(|(k, _)| k);
    found.unwrap_or_else(|| {
        nodes.push(Node {
            manhole: None,
            name: String::new(),
            at: p,
            wide: 0.0,
            top: height(p),
            bottom: z,
        });
        nodes.len() - 1
    })
}

/// The ways of `links` from the longest to the shortest that lie between manholes.
fn chains(class: Class, nodes: &[Node], links: &[Link], out: &mut Vec<Section>) {
    let hole = |k: usize| nodes.get(k).is_some_and(|n| n.manhole.is_some());
    let mut used = BTreeSet::new();
    while out.len() < SECTIONS {
        let starts: BTreeSet<usize> = links
            .iter()
            .enumerate()
            .filter(|(k, l)| !used.contains(k) && hole(l.ends[0]))
            .map(|(_, l)| l.ends[0])
            .collect();
        let length = |way: &[usize]| -> f64 {
            way.iter()
                .filter_map(|k| links.get(*k))
                .map(|l| l.stretch.length)
                .sum()
        };
        let Some(way) = starts
            .into_iter()
            .map(|s| down(links, &used, s))
            .max_by(|a, b| length(a).total_cmp(&length(b)))
            .filter(|w| !w.is_empty())
        else {
            break;
        };
        used.extend(way.iter().copied());
        let way: Vec<&Link> = way.iter().filter_map(|k| links.get(*k)).collect();
        if !way.iter().any(|l| hole(l.ends[1])) {
            continue;
        }
        let places = way.first().map(|l| l.ends[0]);
        let places = places.into_iter().chain(way.iter().map(|l| l.ends[1]));
        out.push(Section {
            class,
            nodes: places.filter_map(|k| nodes.get(k).cloned()).collect(),
            stretches: way.iter().map(|l| l.stretch.clone()).collect(),
            crossings: Vec::new(),
        });
    }
}

/// One section with the rows of its numbers under it; the drawing grows down by it.
#[allow(clippy::too_many_lines, reason = "one drawing from top to bottom")]
fn put(out: &mut Drawn, s: &Section, scale: f64, w: Words) {
    let (low, high) = s
        .nodes
        .iter()
        .flat_map(|n| [n.top, n.bottom])
        .chain(
            s.stretches
                .iter()
                .flat_map(|p| p.ground.iter().map(|g| g[1])),
        )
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
        .find(|v| (high - base) * 1000.0 / v <= TALL)
        .unwrap_or(scale * 2.0);
    let title = format!(
        "{}  1:{scale:.0} / 1:{upright:.0}   {} {} m",
        if s.class == Class::Rain {
            w.t("Rain water", "Yağmur suyu")
        } else {
            w.t("Waste water", "Atık su")
        },
        w.t("least cover", "en az örtü"),
        w.number(s.cover(), 2)
    );
    out.texts
        .push(([0.0, -out.height - 2.0], Side::Left, title, TEXT * 1.2));
    let floor = -out.height - 12.0 - (high - base) * 1000.0 / upright;
    let x = |at: f64| FIRST + at * 1000.0 / scale;
    let y = |z: f64| floor + (z - base) * 1000.0 / upright;
    let end = x(s.length()) + 6.0;
    out.lines.push((vec![[FIRST, floor], [end, floor]], 0.25));
    out.texts
        .push(([FIRST - 1.5, floor], Side::Right, w.number(base, 2), TEXT));
    let mut ways = vec![0.0];
    let mut ground = Vec::new();
    for p in &s.stretches {
        let from = ways.last().copied().unwrap_or(0.0);
        ground.extend(p.ground.iter().map(|g| [x(from + g[0]), y(g[1])]));
        for up in [-0.5, 0.5] {
            let at = |k: usize| y(p.levels[k] + up * p.diameter);
            out.lines
                .push((vec![[x(from), at(0)], [x(from + p.length), at(1)]], 0.35));
        }
        ways.push(from + p.length);
    }
    // The pipes share the points at the manholes, and no line may have a piece without a length.
    ground.dedup_by(|b, a| apart(*a, *b) < 0.01);
    out.lines.push((ground, 0.13));
    for c in &s.crossings {
        // A ring as the cut pipe looks at the two scales, and how much room is left.
        let (across, up) = (c.diameter * 500.0 / scale, c.diameter * 500.0 / upright);
        let ring = (0..=16)
            .map(|k| {
                let (sin, cos) = (std::f64::consts::TAU * f64::from(k) / 16.0).sin_cos();
                [x(c.way) + across * cos, y(c.level) + up * sin]
            })
            .collect();
        out.lines.push((ring, 0.25));
        let kind = if c.class == Class::Rain {
            w.t("rain", "yağmur")
        } else {
            w.t("waste", "atık su")
        };
        let gap = w.number(c.gap.max(0.0), 2);
        let text = if c.gap <= 0.0 {
            format!("{kind}: {}", w.t("CLASH", "ÇAKIŞIYOR"))
        } else {
            format!("{kind}: {} {gap} m", w.t("free", "ara"))
        };
        out.texts.push((
            [x(c.way) + across + 1.0, y(c.level) + up + 1.5],
            Side::Left,
            text,
            TEXT * 0.8,
        ));
    }
    let mut last = f64::NEG_INFINITY;
    let mut numbers: [Vec<(f64, String)>; 5] = Default::default();
    for (k, (n, way)) in s.nodes.iter().zip(&ways).enumerate() {
        let at = x(*way);
        let into = k
            .checked_sub(1)
            .and_then(|k| s.stretches.get(k))
            .map(|p| p.levels[1] - p.diameter / 2.0);
        let away = s.stretches.get(k).map(|p| p.levels[0] - p.diameter / 2.0);
        let invert = away.or(into).unwrap_or(n.bottom);
        out.lines.push((vec![[at, floor], [at, y(invert)]], 0.09));
        if n.manhole.is_some() {
            let half = (n.wide * 500.0 / scale).max(0.8);
            let (l, r, b, t) = (at - half, at + half, y(n.bottom), y(n.top));
            out.lines
                .push((vec![[l, t], [l, b], [r, b], [r, t], [l, t]], 0.25));
        }
        // The numbers of a place too near to the last one are left out.
        if at - last < 11.0 {
            continue;
        }
        last = at;
        if !n.name.is_empty() {
            out.texts
                .push(([at, y(n.top) + 3.0], Side::Middle, n.name.clone(), TEXT));
        }
        let levels = match into.zip(away) {
            Some((i, a)) if (i - a).abs() >= 0.005 => {
                format!("{}/{}", w.number(i, 2), w.number(a, 2))
            }
            _ => w.number(invert, 2),
        };
        let texts = [
            w.number(*way, 1),
            w.number(n.top, 2),
            levels,
            w.number(n.top - invert, 2),
        ];
        for (row, text) in numbers.iter_mut().zip(texts) {
            row.push((at, text));
        }
    }
    let mut pipes: [Vec<(f64, String)>; 2] = Default::default();
    for (p, way) in s.stretches.iter().zip(ways.windows(2)) {
        let middle = x(f64::midpoint(way[0], way[1]));
        let room = p.length * 1000.0 / scale;
        let fall = w.number(p.fall() * 100.0, 1);
        let fall = if w.turkish {
            format!("%{fall}")
        } else {
            format!("{fall}%")
        };
        if room >= 13.0 {
            pipes[0].push((middle, format!("Ø{:.0} {fall}", p.diameter * 1000.0)));
            pipes[1].push((middle, format!("{} m", w.number(p.length, 1))));
        }
    }
    let [way, top_row, invert, depth, _] = numbers;
    let [size, long] = pipes;
    let mut top = floor;
    for (name, texts) in [
        (w.t("Distance", "Ara mesafe toplamı"), way),
        (w.t("Cover level", "Zemin/kapak kotu"), top_row),
        (w.t("Invert level", "Akar kotu"), invert),
        (w.t("Depth", "Derinlik"), depth),
        (w.t("Pipe and fall", "Boru ve eğim"), size),
        (w.t("Length", "Boy"), long),
    ] {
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
    // Beside the numbers of the first manhole, which stand around its line.
    let left = FIRST - 5.0;
    out.lines.push((vec![[left, floor], [left, top]], 0.13));
    out.height = -top + 6.0;
}

/// The sections in `language`, not wider than [`width`] says for `size`. Without pipes between
/// manholes it has its title only.
#[must_use]
pub fn drawing(snapshot: &Snapshot, size: f64, language: &str) -> Drawn {
    let w = Words {
        turkish: turkish(language),
    };
    let mut out = Drawn {
        width: width(size),
        height: TITLE * 2.0,
        ..Drawn::default()
    };
    let title = w.t("Drains in the ground", "Bina dışı pis su ve yağmur suyu");
    out.texts
        .push(([0.0, -TITLE], Side::Left, title.to_owned(), TITLE));
    let all = sections(snapshot);
    let longest = all.iter().map(Section::length).fold(0.0, f64::max);
    let (_, scale) = stations(longest, out.width - FIRST - 12.0);
    for s in &all {
        put(&mut out, s, scale, w);
    }
    out
}

#[cfg(test)]
mod tests {
    use arc_base::id::Identifier as _;

    use super::*;

    fn stretch(ends: [P; 2], levels: [f64; 2]) -> Stretch {
        let length = apart(ends[0], ends[1]);
        Stretch {
            run: ObjectId::from_u128(1),
            ends,
            length,
            levels,
            diameter: 0.2,
            flow: 0.0,
            ground: vec![[0.0, 0.0], [length, 0.0]],
        }
    }

    #[test]
    fn a_drain_across_another_tells_the_room_between_them() {
        let own = stretch([[0.0, 0.0], [10.0, 0.0]], [-1.0, -1.1]);
        let section = Section {
            class: Class::Soil,
            nodes: Vec::new(),
            stretches: vec![own.clone()],
            crossings: Vec::new(),
        };
        assert!((section.cover() - 0.9).abs() < 1.0e-9);
        let all = [
            (Class::Soil, own),
            (
                Class::Rain,
                stretch([[4.0, 2.0], [4.0, -2.0]], [-0.5, -0.6]),
            ),
            // It ends in the first place, and one that stays beside.
            (
                Class::Rain,
                stretch([[0.0, 2.0], [0.0, -2.0]], [-0.5, -0.6]),
            ),
            (Class::Rain, stretch([[4.0, 2.0], [4.0, 1.0]], [-0.5, -0.6])),
        ];
        let found = crossings(&section, &all);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!((found[0].way - 4.0).abs() < 1.0e-9);
        assert!((found[0].gap - (1.04 - 0.55 - 0.2)).abs() < 1.0e-9);
    }
}
