//! Building volumes for a site, tried in great number: bars, blocks, angles, horseshoes and rings
//! in many sizes and directions, held against what may be built, and valued by the floor area, the
//! daylight, the compactness and the winter sun on their facades. Nothing here is stored.

use std::collections::BTreeMap;

use arc_doc::Snapshot;

use crate::coordinates::Coordinates;
use crate::mass::{self, Mass};
use crate::targets::{self, Targets};
use crate::types::{MASS, PROPERTY_LINE};
use crate::{site_region, spatial, topo};

/// A point of the plan.
type P = [f64; 2];

/// How deep daylight reaches behind a facade, in meters.
const LIT: f64 = 6.0;
/// The least width of a courtyard or of the space between two arms, in meters.
const COURT: f64 = 8.0;
/// The least length of a building, in meters.
const SHORTEST: f64 = 8.0;
/// The depths a wing is tried in when none is given, in meters.
const DEPTHS: [f64; 3] = [11.0, 14.0, 18.0];
/// The number of lengths tried across the site.
const SIZES: u32 = 12;
/// The places tried between one end of the site and the other.
const PLACES: u32 = 9;
/// How many volumes of each form the sun is worked out for.
const FINALISTS: usize = 250;
/// The distance of the points the daylight is counted at, in meters.
const GRID: f64 = 1.5;
/// The most neighbors that throw shadows.
const MAX_NEIGHBORS: usize = 60;

/// What may be built.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rules {
    /// The most storeys.
    pub storeys: u32,
    /// The height of a storey in meters.
    pub storey_height: f64,
    /// The largest footprint in square meters; infinite for no limit.
    pub footprint: f64,
    /// The largest floor area in square meters; infinite for no limit.
    pub floor: f64,
    /// The depth of a wing in meters; `None` tries several.
    pub depth: Option<f64>,
}

impl Rules {
    /// What the targets of the project allow, four storeys of three meters where they say nothing.
    #[must_use]
    pub fn of(targets: &Targets, plot: f64) -> Self {
        let part = |share: f64| {
            if share > 0.0 && plot > 0.0 {
                share * plot
            } else {
                f64::INFINITY
            }
        };
        Self {
            storeys: if targets.storeys > 0 {
                targets.storeys
            } else {
                4
            },
            storey_height: 3.0,
            footprint: part(targets.coverage),
            floor: part(targets.ratio),
            depth: None,
        }
    }

    /// Whether every number is in range.
    #[must_use]
    pub fn valid(&self) -> bool {
        (1..=100).contains(&self.storeys)
            && (2.0..=10.0).contains(&self.storey_height)
            && self.footprint > 0.0
            && self.floor > 0.0
            && self.depth.is_none_or(|d| (5.0..=60.0).contains(&d))
    }
}

/// How much each quality counts, zero for not at all.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weights {
    /// The floor area that is reached.
    pub area: f64,
    /// The part of the floors near a facade.
    pub daylight: f64,
    /// Little facade and roof for the floor area.
    pub compact: f64,
    /// The winter sun on the facades.
    pub sun: f64,
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            area: 2.0,
            daylight: 1.0,
            compact: 1.0,
            sun: 1.0,
        }
    }
}

/// The form of a volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    /// A wing.
    Bar,
    /// A deep rectangle.
    Block,
    /// Two wings at a corner.
    Angle,
    /// Three wings around an open court.
    Horseshoe,
    /// Four wings around a closed court.
    Ring,
}

impl Form {
    /// The name of the form in commands.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Block => "block",
            Self::Angle => "angle",
            Self::Horseshoe => "horseshoe",
            Self::Ring => "ring",
        }
    }
}

/// A volume that fits the site and the rules.
#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    /// Its form.
    pub form: Form,
    /// The outline, counterclockwise.
    pub outline: Vec<P>,
    /// The closed court, clockwise.
    pub court: Option<Vec<P>>,
    /// The number of storeys.
    pub storeys: u32,
    /// The height in meters.
    pub height: f64,
    /// The footprint in square meters.
    pub footprint: f64,
    /// The floor area on all storeys in square meters.
    pub area: f64,
    /// The part of the floors within reach of daylight, 0 to 1.
    pub daylight: f64,
    /// The facade, roof and lowest floor for each square meter of floor.
    pub envelope: f64,
    /// The mean hours of sun on the facades on the shortest day.
    pub sun: f64,
    /// The value by the weights, 0 to 1.
    pub score: f64,
}

/// What stands around the site: an outline with its base and top.
pub type Neighbor = (Vec<P>, f64, f64);

/// The site to build on.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Site {
    /// What a building has to stay inside.
    pub outline: Vec<P>,
    /// The area of the plot in square meters.
    pub plot: f64,
    /// The elevation the volumes stand on.
    pub base: f64,
    /// What throws shadows on it.
    pub neighbors: Vec<Neighbor>,
}

impl Site {
    /// The largest parcel with its setbacks; `None` without a closed property line.
    #[must_use]
    pub fn of(snapshot: &Snapshot, base: f64) -> Option<Self> {
        let outline = spatial::objects(snapshot, PROPERTY_LINE)
            .iter()
            .filter_map(|o| {
                site_region::setback_outline(&o.values).or_else(|| site_region::parcel(&o.values))
            })
            .max_by(|a, b| topo::area(a).abs().total_cmp(&topo::area(b).abs()))?;
        let plot = targets::ratios(snapshot, &Targets::of(snapshot)).plot;
        Some(Self::around(snapshot, outline, plot, base))
    }

    /// The site inside `outline`, with the masses that stand beside it as its neighbors.
    #[must_use]
    pub fn around(snapshot: &Snapshot, outline: Vec<P>, plot: f64, base: f64) -> Self {
        let neighbors = spatial::objects(snapshot, MASS)
            .iter()
            .filter_map(|o| Some((Mass::from_values(&o.values)?, o)))
            .filter(|(m, _)| !m.void && !topo::contains(&outline, m.center()))
            .take(MAX_NEIGHBORS)
            .map(|(m, o)| {
                let low = mass::base(snapshot, o, &m);
                let high = low + m.extent().1;
                (m.points, low, high)
            })
            .collect();
        Self {
            outline,
            plot,
            base,
            neighbors,
        }
    }
}

fn real(n: usize) -> f64 {
    u32::try_from(n).map_or(f64::from(u32::MAX), f64::from)
}

fn sides(ring: &[P]) -> impl Iterator<Item = (P, P)> + '_ {
    ring.iter()
        .copied()
        .zip(ring.iter().copied().cycle().skip(1))
}

fn length((a, b): (P, P)) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn turned(p: P, turn: f64) -> P {
    let (sin, cos) = turn.sin_cos();
    [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos]
}

fn bounds(ring: &[P]) -> (P, P) {
    ring.iter().fold(
        ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
        |(low, high), p| {
            (
                [low[0].min(p[0]), low[1].min(p[1])],
                [high[0].max(p[0]), high[1].max(p[1])],
            )
        },
    )
}

/// Whether the sides `a` and `b` cross between their ends.
fn cross(a: (P, P), b: (P, P)) -> bool {
    let side = |(s, e): (P, P), p: P| (e[0] - s[0]) * (p[1] - s[1]) - (e[1] - s[1]) * (p[0] - s[0]);
    side(a, b.0) * side(a, b.1) < 0.0 && side(b, a.0) * side(b, a.1) < 0.0
}

/// Whether `ring` lies inside `site`; touching its lines is allowed.
fn fits(ring: &[P], site: &[P]) -> bool {
    let (low, high) = bounds(ring);
    let middle = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
    let inner: Vec<P> = ring
        .iter()
        .map(|p| [0, 1].map(|k: usize| middle[k] + (p[k] - middle[k]) * 0.999))
        .collect();
    inner.iter().all(|p| topo::contains(site, *p))
        && !sides(&inner).any(|a| sides(site).any(|b| cross(a, b)))
}

/// The outline of a form of `w` by `d` with wings of the depth `t`, from the origin on.
fn shape(form: Form, [w, d]: P, t: f64) -> Option<(Vec<P>, Option<Vec<P>>)> {
    let rect = vec![[0.0, 0.0], [w, 0.0], [w, d], [0.0, d]];
    let open = 2.0 * t + COURT;
    match form {
        Form::Bar => (w >= t).then(|| (vec![[0.0, 0.0], [w, 0.0], [w, t], [0.0, t]], None)),
        Form::Block => (d >= 1.3 * t && w >= d).then_some((rect, None)),
        Form::Angle => (w >= 1.6 * t && d >= 1.6 * t).then(|| {
            let ring = vec![[0.0, 0.0], [w, 0.0], [w, t], [t, t], [t, d], [0.0, d]];
            (ring, None)
        }),
        Form::Horseshoe => (w >= open && d >= 1.6 * t).then(|| {
            let ring = vec![
                [0.0, 0.0],
                [w, 0.0],
                [w, d],
                [w - t, d],
                [w - t, t],
                [t, t],
                [t, d],
                [0.0, d],
            ];
            (ring, None)
        }),
        Form::Ring => (w >= d && d >= open).then(|| {
            let court = vec![[t, t], [t, d - t], [w - t, d - t], [w - t, t]];
            (rect, Some(court))
        }),
    }
}

/// The directions volumes are tried in: along the longest sides of the site, and to the south.
fn directions(site: &[P], north: f64) -> Vec<f64> {
    let quarter = std::f64::consts::FRAC_PI_2;
    let mut edges: Vec<(P, P)> = sides(site).collect();
    edges.sort_by(|a, b| length(*b).total_cmp(&length(*a)));
    let mut out: Vec<f64> = Vec::new();
    for turn in edges
        .iter()
        .take(3)
        .map(|(a, b)| (b[1] - a[1]).atan2(b[0] - a[0]))
        .chain([north])
    {
        let turn = turn.rem_euclid(quarter);
        let near = |o: &f64| {
            let off = (turn - o).abs();
            off.min(quarter - off) < 0.03
        };
        if !out.iter().any(near) {
            out.push(turn);
        }
    }
    out
}

/// The part of the floor inside `rings` that lies within reach of a facade.
fn daylight(rings: &[&[P]]) -> f64 {
    let Some(outer) = rings.first() else {
        return 0.0;
    };
    let (low, high) = bounds(outer);
    let (mut all, mut lit) = (0_u32, 0_u32);
    let mut y = low[1] + GRID / 2.0;
    while y < high[1] {
        let mut x = low[0] + GRID / 2.0;
        while x < high[0] {
            let p = [x, y];
            x += GRID;
            let inside = topo::contains(outer, p)
                && !rings.iter().skip(1).any(|court| topo::contains(court, p));
            if inside {
                all += 1;
                let near = rings
                    .iter()
                    .flat_map(|r| sides(r))
                    .any(|(a, b)| crate::pick::segment_distance(a, b, p) <= LIT);
                lit += u32::from(near);
            }
        }
        y += GRID;
    }
    if all == 0 {
        1.0
    } else {
        f64::from(lit) / f64::from(all)
    }
}

/// Whether the prism over `ring` from `low` to `high` stands between `at` and the sun at `way`.
fn blocks(ring: &[P], (low, high): (f64, f64), at: [f64; 3], way: [f64; 3]) -> bool {
    sides(ring).any(|(a, b)| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let den = way[0] * d[1] - way[1] * d[0];
        if den.abs() < 1.0e-9 {
            return false;
        }
        let off = [a[0] - at[0], a[1] - at[1]];
        let far = (off[0] * d[1] - off[1] * d[0]) / den;
        let along = (off[0] * way[1] - off[1] * way[0]) / den;
        let z = at[2] + far * way[2];
        far > 0.05 && (0.0..=1.0).contains(&along) && z > low && z < high
    })
}

/// The mean hours of sun on the facades of `v`, by their length, at a quarter and three quarters of
/// the height.
fn sun(v: &Variant, site: &Site, ways: &[[f64; 3]]) -> f64 {
    let own: Vec<&[P]> = [Some(&v.outline), v.court.as_ref()]
        .into_iter()
        .flatten()
        .map(Vec::as_slice)
        .collect();
    let top = site.base + v.height;
    let (mut sum, mut all) = (0.0, 0.0);
    for (a, b) in own.iter().flat_map(|r| sides(r)) {
        let l = length((a, b)).max(1.0e-9);
        // The outside is on the right of a side, around the court as well.
        let out = [(b[1] - a[1]) / l, (a[0] - b[0]) / l];
        for (t, rise) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
            let at = [
                a[0] + (b[0] - a[0]) * t + out[0] * 0.02,
                a[1] + (b[1] - a[1]) * t + out[1] * 0.02,
                site.base + v.height * rise,
            ];
            let seen = ways
                .iter()
                .filter(|w| {
                    w[0] * out[0] + w[1] * out[1] > 1.0e-3
                        && !own.iter().any(|r| blocks(r, (site.base, top), at, **w))
                        && !site
                            .neighbors
                            .iter()
                            .any(|(r, low, high)| blocks(r, (*low, *high), at, **w))
                })
                .count();
            sum += real(seen) * l;
            all += l;
        }
    }
    sum / all * crate::sunshine::HOURS_OF_A_WAY
}

/// The first place, from the middle of the slack outwards, where the volume fits the site.
fn placed(
    (ring, court): (Vec<P>, Option<Vec<P>>),
    (low, slack): (P, P),
    (turn, half): (f64, f64),
    site: &[P],
) -> Option<(Vec<P>, Option<Vec<P>>)> {
    let size = bounds(&ring).1;
    let mut places: Vec<P> = (0..PLACES)
        .flat_map(|i| (0..PLACES).map(move |j| [i, j]))
        .map(|at| at.map(|k| f64::from(k) / f64::from(PLACES - 1)))
        .collect();
    places.sort_by(|a, b| {
        let off = |p: &P| (p[0] - 0.5).hypot(p[1] - 0.5);
        off(a).total_cmp(&off(b))
    });
    places.into_iter().find_map(|[s, t]| {
        let put = |ring: &[P]| -> Vec<P> {
            ring.iter()
                .map(|p| {
                    // Half turns go about the middle of the volume.
                    let p = if half > 0.0 {
                        [size[0] - p[0], size[1] - p[1]]
                    } else {
                        *p
                    };
                    let p = [low[0] + slack[0] * s + p[0], low[1] + slack[1] * t + p[1]];
                    turned(p, turn)
                })
                .collect()
        };
        let out = put(&ring);
        fits(&out, site).then(|| (out, court.as_deref().map(put)))
    })
}

/// The volume with its figures, all but the sun; `None` when the rules leave no storey of it.
fn valued(form: Form, outline: Vec<P>, court: Option<Vec<P>>, rules: &Rules) -> Option<Variant> {
    let round = |ring: Vec<P>| -> Vec<P> {
        ring.into_iter()
            .map(|p| p.map(|v| (v * 1000.0).round() / 1000.0))
            .collect()
    };
    let (outline, court) = (round(outline), court.map(round));
    let hole = court.as_deref().map_or(0.0, |c| topo::area(c).abs());
    let footprint = topo::area(&outline).abs() - hole;
    if footprint > rules.footprint * 1.0001 {
        return None;
    }
    let storeys = (1..=rules.storeys)
        .take_while(|n| f64::from(*n) * footprint <= rules.floor * 1.0001)
        .last()?;
    let height = f64::from(storeys) * rules.storey_height;
    let area = f64::from(storeys) * footprint;
    let around: f64 = sides(&outline).map(length).sum::<f64>()
        + court
            .as_deref()
            .map_or(0.0, |c| sides(c).map(length).sum::<f64>());
    Some(Variant {
        form,
        storeys,
        height,
        footprint,
        area,
        daylight: 0.0,
        envelope: (around * height + 2.0 * footprint) / area,
        sun: 0.0,
        score: 0.0,
        outline,
        court,
    })
}

/// Every volume that fits, without daylight and sun.
fn tried(site: &Site, rules: &Rules, north: f64, go_on: &dyn Fn() -> bool) -> Option<Vec<Variant>> {
    let quarter = std::f64::consts::FRAC_PI_2;
    let depths = rules.depth.map_or(DEPTHS.to_vec(), |d| vec![d]);
    let mut out = Vec::new();
    for base in directions(&site.outline, north) {
        for turn in [base, base + quarter] {
            if !go_on() {
                return None;
            }
            let frame: Vec<P> = site.outline.iter().map(|p| turned(*p, -turn)).collect();
            let (low, high) = bounds(&frame);
            let reach = [high[0] - low[0], high[1] - low[1]];
            let step = reach.map(|r| (r / f64::from(SIZES)).max(1.0));
            let sizes = |k: usize| -> Vec<f64> {
                (0..SIZES)
                    .map(|i| ((reach[k] - f64::from(i) * step[k]) * 10.0).floor() / 10.0)
                    .filter(|s| *s >= SHORTEST.min(rules.depth.unwrap_or(SHORTEST)))
                    .collect()
            };
            let mut one = |form: Form, size: P, depth: f64| {
                let Some(made) = shape(form, size, depth) else {
                    return;
                };
                let slack = [0, 1].map(|k: usize| reach[k] - bounds(&made.0).1[k]);
                if slack.iter().any(|s| *s < -1.0e-6) {
                    return;
                }
                // Forms with an open side are tried toward both ends.
                let halves: &[f64] = match form {
                    Form::Angle | Form::Horseshoe => &[0.0, 1.0],
                    _ => &[0.0],
                };
                for half in halves {
                    let at = (low, slack);
                    out.extend(
                        placed(made.clone(), at, (turn, *half), &site.outline)
                            .and_then(|(outline, court)| valued(form, outline, court, rules)),
                    );
                }
            };
            for depth in &depths {
                for w in sizes(0) {
                    one(Form::Bar, [w, *depth], *depth);
                    for d in sizes(1) {
                        for form in [Form::Block, Form::Angle, Form::Horseshoe, Form::Ring] {
                            one(form, [w, d], *depth);
                        }
                    }
                }
            }
        }
    }
    Some(out)
}

/// Gives every volume its value among the others.
fn score(variants: &mut [Variant], floor: f64, weights: &Weights) {
    let most = |of: fn(&Variant) -> f64| variants.iter().map(of).fold(1.0e-9, f64::max);
    let area = if floor.is_finite() {
        floor
    } else {
        most(|v| v.area)
    };
    let sun = most(|v| v.sun);
    let envelope = variants
        .iter()
        .map(|v| v.envelope)
        .fold(f64::INFINITY, f64::min);
    let all = weights.area + weights.daylight + weights.compact + weights.sun;
    for v in variants.iter_mut() {
        v.score = (weights.area * (v.area / area).min(1.0)
            + weights.daylight * v.daylight
            + weights.compact * envelope / v.envelope
            + weights.sun * v.sun / sun)
            / all.max(1.0e-9);
    }
    variants.sort_by(|a, b| b.score.total_cmp(&a.score));
}

/// Whether `a` and `b` are nearly the same proposal.
fn alike(a: &Variant, b: &Variant) -> bool {
    let near = |a: f64, b: f64, off: f64| (a - b).abs() <= off * a.max(b);
    let ways = |v: &Variant| {
        let first = sides(&v.outline).max_by(|a, b| length(*a).total_cmp(&length(*b)));
        first.map_or(0.0, |(a, b)| {
            (b[1] - a[1])
                .atan2(b[0] - a[0])
                .rem_euclid(std::f64::consts::PI)
        })
    };
    a.form == b.form
        && near(a.footprint, b.footprint, 0.15)
        && near(a.area, b.area, 0.15)
        && (ways(a) - ways(b)).abs() < 0.2
}

/// The best `count` volumes for `site` that differ from each other, the best first, and how many
/// were tried. `None` when `go_on` ends the work.
#[must_use]
pub fn explore(
    site: &Site,
    rules: &Rules,
    weights: &Weights,
    (latitude, north): (f64, f64),
    count: usize,
    go_on: &dyn Fn() -> bool,
) -> Option<(Vec<Variant>, usize)> {
    if !rules.valid() || topo::area(&site.outline).abs() < SHORTEST {
        return Some((Vec::new(), 0));
    }
    let mut all = tried(site, rules, north, go_on)?;
    let number = all.len();
    for v in &mut all {
        if !go_on() {
            return None;
        }
        let court = v.court.as_deref();
        let rings: Vec<&[P]> = [Some(v.outline.as_slice()), court]
            .into_iter()
            .flatten()
            .collect();
        v.daylight = daylight(&rings);
    }
    score(&mut all, rules.floor, weights);
    let mut taken: BTreeMap<Form, usize> = BTreeMap::new();
    all.retain(|v| {
        let n = taken.entry(v.form).or_default();
        *n += 1;
        *n <= FINALISTS
    });
    // The shortest day of the year, on the side of the equator the site is.
    let day = if latitude < 0.0 { (6, 21) } else { (12, 21) };
    let ways = crate::sunshine::ways(latitude, north, day.0, day.1);
    for v in &mut all {
        if !go_on() {
            return None;
        }
        v.sun = sun(v, site, &ways);
    }
    score(&mut all, rules.floor, weights);
    let mut best: Vec<Variant> = Vec::new();
    for v in all {
        if best.len() >= count {
            break;
        }
        if !best.iter().any(|b| alike(b, &v)) {
            best.push(v);
        }
    }
    Some((best, number))
}

/// The latitude and the direction of true north the volumes of the project are valued with.
#[must_use]
pub fn place(snapshot: &Snapshot) -> (f64, f64) {
    (
        crate::performance::Settings::of(snapshot).latitude,
        Coordinates::of(snapshot).true_north,
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    fn site() -> Site {
        // 60 by 40 m with a corner cut off.
        let outline = vec![
            [0.0, 0.0],
            [60.0, 0.0],
            [60.0, 25.0],
            [45.0, 40.0],
            [0.0, 40.0],
        ];
        Site {
            plot: topo::area(&outline).abs(),
            outline,
            ..Site::default()
        }
    }

    const RULES: Rules = Rules {
        storeys: 5,
        storey_height: 3.0,
        footprint: 900.0,
        floor: 3000.0,
        depth: None,
    };

    fn best(site: &Site, weights: Weights) -> Vec<Variant> {
        let (best, tried) = explore(site, &RULES, &weights, (41.0, 0.0), 8, &|| true).unwrap();
        assert!(tried > 200, "{tried}");
        best
    }

    #[test]
    fn the_best_volumes_keep_the_rules_and_differ() {
        let site = site();
        let found = best(&site, Weights::default());
        assert!(found.len() >= 5, "{found:#?}");
        for v in &found {
            assert!(fits(&v.outline, &site.outline), "{v:?}");
            assert!(v.footprint <= 900.1 && v.area <= 3000.5 && v.storeys <= 5);
            assert!((v.area - v.footprint * f64::from(v.storeys)).abs() < 1.0e-6);
            assert!((0.0..=1.0).contains(&v.score));
        }
        assert!(found[0].area > 2700.0, "{:?}", found[0]);
        assert!(found.windows(2).all(|w| w[0].score >= w[1].score));
        assert!(
            explore(&site, &RULES, &Weights::default(), (41.0, 0.0), 8, &|| {
                false
            })
            .is_none()
        );
    }

    #[test]
    fn the_weights_choose_the_form() {
        let only = |daylight, compact, sun| Weights {
            area: 0.0,
            daylight,
            compact,
            sun,
        };
        let light = &best(&site(), only(1.0, 0.0, 0.0))[0];
        assert!(light.daylight > 0.99);
        let compact = &best(&site(), only(0.0, 1.0, 0.0))[0];
        assert_eq!(compact.form, Form::Block);
        // A long side to the south gets the most sun, and a tower before it takes it away.
        let sunny = &best(&site(), only(0.0, 0.0, 1.0))[0];
        assert!(sunny.sun > 3.0, "{sunny:?}");
        let mut shaded = site();
        shaded.neighbors.push((
            vec![[-50.0, -12.0], [110.0, -12.0], [110.0, -5.0], [-50.0, -5.0]],
            0.0,
            60.0,
        ));
        let dark = &best(&shaded, only(0.0, 0.0, 1.0))[0];
        assert!(dark.sun < sunny.sun / 2.0, "{} {}", dark.sun, sunny.sun);
    }
}
