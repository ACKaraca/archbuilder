//! The riser diagram of the services: every storey as a line, each riser as an upright on it with
//! its sizes, and at each storey what the riser serves there; after them the panels with the
//! lines that feed them. It is not to scale and is derived from the runs, the components and the
//! circuits, never stored.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::circuit::{self, Diagram};
use crate::family::loaded::{self, Component};
use crate::network::Network;
use crate::{spatial, types};

/// The height of a storey on the paper, in millimeters.
const STOREY: f64 = 36.0;
/// The room for the names of the storeys, and the width of a riser, in millimeters.
const NAMES: f64 = 38.0;
const RISER: f64 = 52.0;
/// The width and height of a panel and the way from one to the next, in millimeters.
const PANEL: [f64; 2] = [16.0, 9.0];
const BESIDE: f64 = 34.0;
/// The least height an upright of a riser has, in meters: more than a bend over a false ceiling.
const UPRIGHT: f64 = 1.0;
/// How far uprights of one riser stand from each other in plan, in meters.
const SAME: f64 = 0.15;
/// The most lines of what is served on a storey.
const LINES: usize = 7;

/// An upright stretch of a run.
#[derive(Debug, Clone)]
struct Upright {
    run: ObjectId,
    at: [f64; 2],
    low: f64,
    high: f64,
    size: String,
}

/// A riser: uprights over each other that belong to one system.
#[derive(Debug, Clone)]
pub struct Riser {
    /// The name of its system, or of its first run without one.
    pub name: String,
    uprights: Vec<Upright>,
    /// What it serves on each storey: the names with how many there are.
    pub serves: BTreeMap<ObjectId, BTreeMap<String, usize>>,
}

/// The risers of the document, by system and then in the order of their place.
#[must_use]
pub fn risers(snapshot: &Snapshot) -> Vec<Riser> {
    let net = Network::of(snapshot);
    let mut found: Vec<(String, Riser)> = Vec::new();
    for d in &net.runs {
        let system = d.system.as_ref();
        let key = system.map_or_else(|| "~".to_owned(), |s| s.id.to_string());
        for pair in d.world_path().windows(2) {
            let [a, b] = [pair[0], pair[1]];
            let (rise, along) = ((b[2] - a[2]).abs(), (b[0] - a[0]).hypot(b[1] - a[1]));
            if rise < UPRIGHT || rise < 2.0 * along {
                continue;
            }
            let upright = Upright {
                run: d.id,
                at: [a[0], a[1]],
                low: a[2].min(b[2]),
                high: a[2].max(b[2]),
                size: d.run.size_text(),
            };
            let near = found.iter_mut().find(|(k, r)| {
                *k == key
                    && r.uprights
                        .iter()
                        .any(|u| (u.at[0] - upright.at[0]).hypot(u.at[1] - upright.at[1]) <= SAME)
            });
            match near {
                Some((_, riser)) => riser.uprights.push(upright),
                None => found.push((
                    key.clone(),
                    Riser {
                        name: system.map_or_else(|| d.name.clone(), |s| s.name.clone()),
                        uprights: vec![upright],
                        serves: BTreeMap::new(),
                    },
                )),
            }
        }
    }
    let next = neighbors(&net);
    let upright: BTreeSet<ObjectId> = found
        .iter()
        .flat_map(|(_, r)| r.uprights.iter().map(|u| u.run))
        .collect();
    let mut risers: Vec<Riser> = found.into_iter().map(|(_, r)| r).collect();
    for riser in &mut risers {
        riser.serves = served(snapshot, riser, &next, &upright);
        riser.uprights.sort_by(|a, b| a.low.total_cmp(&b.low));
    }
    risers.sort_by(|a, b| {
        let at = |r: &Riser| r.uprights.first().map_or([0.0; 2], |u| u.at);
        a.name
            .cmp(&b.name)
            .then(at(a)[0].total_cmp(&at(b)[0]))
            .then(at(a)[1].total_cmp(&at(b)[1]))
    });
    risers
}

/// What meets what: runs and components by the ends that are joined.
pub(crate) fn neighbors(net: &Network) -> BTreeMap<ObjectId, BTreeSet<ObjectId>> {
    let mut next: BTreeMap<ObjectId, BTreeSet<ObjectId>> = BTreeMap::new();
    let of = |i: usize| net.ports.get(i).map(|p| p.element);
    let links = net.links.iter().filter_map(|(i, j)| of(*i).zip(of(*j)));
    let tees = net.tees.iter().filter_map(|(i, run)| Some((of(*i)?, *run)));
    for (a, b) in links.chain(tees) {
        next.entry(a).or_default().insert(b);
        next.entry(b).or_default().insert(a);
    }
    next
}

/// The components a riser reaches without another riser between, by storey.
fn served(
    snapshot: &Snapshot,
    riser: &Riser,
    next: &BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    uprights: &BTreeSet<ObjectId>,
) -> BTreeMap<ObjectId, BTreeMap<String, usize>> {
    let mut seen: BTreeSet<ObjectId> = riser.uprights.iter().map(|u| u.run).collect();
    let mut wait: Vec<ObjectId> = seen.iter().copied().collect();
    let mut out: BTreeMap<ObjectId, BTreeMap<String, usize>> = BTreeMap::new();
    while let Some(id) = wait.pop() {
        for other in next.get(&id).into_iter().flatten() {
            if uprights.contains(other) || !seen.insert(*other) {
                continue;
            }
            let component = spatial::get(snapshot, *other)
                .filter(|_| spatial::type_of(snapshot, *other).as_deref() == Some(types::COMPONENT))
                .and_then(|o| Component::of(&o));
            match component {
                // A basin ends its branch; a valve or a trap stands in the way of one.
                Some(c) => {
                    let ends = next.get(other).map_or(0, BTreeSet::len);
                    if ends > 1 {
                        wait.push(*other);
                    }
                    if let Some(storey) = c.storey {
                        *out.entry(storey)
                            .or_default()
                            .entry(kind_of(snapshot, &c))
                            .or_default() += 1;
                    }
                }
                None => wait.push(*other),
            }
        }
    }
    out
}

/// What a component is called: its family.
pub(crate) fn kind_of(snapshot: &Snapshot, component: &Component) -> String {
    loaded::family_of(snapshot, component.family_type)
        .or(Some(component.family_type))
        .and_then(|id| spatial::get(snapshot, id))
        .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
        .unwrap_or_else(|| component.name.clone())
}

/// The storeys of all buildings by their height, those at one height together.
fn levels(snapshot: &Snapshot) -> Vec<(f64, String, Vec<ObjectId>)> {
    let mut out: Vec<(f64, String, Vec<ObjectId>)> = Vec::new();
    for storey in spatial::objects(snapshot, types::STOREY) {
        let z = spatial::storey_elevation(snapshot, &storey);
        let name = types::text(&storey.values, 0).unwrap_or_default();
        match out.iter_mut().find(|(at, ..)| (at - z).abs() < 0.05) {
            Some((_, _, ids)) => ids.push(storey.id),
            None => out.push((z, name.to_owned(), vec![storey.id])),
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The diagram, in millimeters from its top left corner with y up; empty without risers and
/// panels.
#[must_use]
pub fn diagram(snapshot: &Snapshot) -> Diagram {
    let levels = levels(snapshot);
    let risers = risers(snapshot);
    let boards = circuit::boards(snapshot);
    let mut out = Diagram::default();
    if levels.is_empty() || (risers.is_empty() && boards.is_empty()) {
        return out;
    }
    let count = |n: usize| f64::from(u32::try_from(n).unwrap_or(0));
    out.height = STOREY * count(levels.len()) + 30.0;
    // The line of storey `k`, and of a height between two.
    let line = |k: usize| -STOREY * count(levels.len() - k);
    let y = |z: f64| {
        let k = levels.iter().rposition(|l| l.0 <= z + 1.0e-6).unwrap_or(0);
        let from = levels.get(k).map_or(0.0, |l| l.0);
        let high = levels.get(k + 1).map_or(3.0, |l| (l.0 - from).max(0.5));
        line(k) + ((z - from) / high).clamp(-0.4, 0.95) * STOREY
    };
    let mut x = NAMES;
    for (n, riser) in risers.iter().enumerate() {
        let foot = draw_riser(&mut out, riser, x + 6.0, &y);
        out.texts
            .push(([x, foot - 5.0], format!("{}  {}", n + 1, riser.name)));
        for (k, (_, _, ids)) in levels.iter().enumerate() {
            let mut lines: BTreeMap<&str, usize> = BTreeMap::new();
            for (name, n) in ids.iter().filter_map(|s| riser.serves.get(s)).flatten() {
                *lines.entry(name).or_default() += n;
            }
            if lines.is_empty() {
                continue;
            }
            let at = line(k) + 6.0;
            out.lines.push([[x + 6.0, at], [x + 13.0, at]]);
            for (row, (name, n)) in lines.iter().take(LINES).enumerate() {
                let up = at + count(row) * 3.6;
                out.texts.push(([x + 14.0, up], format!("{n} x {name}")));
            }
        }
        x += RISER;
    }
    let places = draw_panels(&mut out, snapshot, &boards, &levels, x, &line);
    x += places;
    for (k, (z, name, _)) in levels.iter().enumerate() {
        out.lines.push([[0.0, line(k)], [x, line(k)]]);
        out.texts.push(([0.0, line(k) + 6.5], name.clone()));
        out.texts.push(([0.0, line(k) + 2.5], format!("{z:+.2}")));
    }
    out.width = x;
    out
}

/// Draws the uprights of `riser` at `x` with the size where it changes; returns how low it goes.
fn draw_riser(out: &mut Diagram, riser: &Riser, x: f64, y: &dyn Fn(f64) -> f64) -> f64 {
    let mut foot = f64::MAX;
    let mut size = "";
    for u in &riser.uprights {
        let (low, high) = (y(u.low), y(u.high));
        foot = foot.min(low);
        // Two strokes close to each other: a riser is told from the lines of the storeys.
        out.lines.push([[x - 0.4, low], [x - 0.4, high]]);
        out.lines.push([[x + 0.4, low], [x + 0.4, high]]);
        if u.size != size {
            out.texts
                .push(([x - 6.0, f64::midpoint(low, high)], u.size.clone()));
            size = &u.size;
        }
    }
    foot
}

/// Draws the panels on their storeys from `x0` on, each with the line of the circuit that feeds
/// it; returns the width taken.
fn draw_panels(
    out: &mut Diagram,
    snapshot: &Snapshot,
    boards: &[circuit::Board],
    levels: &[(f64, String, Vec<ObjectId>)],
    x0: f64,
    line: &dyn Fn(usize) -> f64,
) -> f64 {
    let mut place: BTreeMap<ObjectId, [f64; 2]> = BTreeMap::new();
    let mut taken = vec![0.0; levels.len()];
    for board in boards {
        let Some(id) = board.id else { continue };
        let storey = spatial::get(snapshot, id).and_then(|o| o.header.owner);
        let Some(k) = storey.and_then(|s| levels.iter().position(|l| l.2.contains(&s))) else {
            continue;
        };
        let Some(next) = taken.get_mut(k) else {
            continue;
        };
        // Those that feed others stand first, so the line to a fed one goes beside it.
        let at = [x0 + *next + 4.0, line(k) + 5.0];
        *next += BESIDE;
        place.insert(id, at);
        let [w, h] = PANEL;
        let corners = [
            at,
            [at[0] + w, at[1]],
            [at[0] + w, at[1] + h],
            [at[0], at[1] + h],
        ];
        for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
            out.lines.push([*a, *b]);
        }
        // The diagonal of the sign of a distribution board.
        out.lines.push([at, [at[0] + w, at[1] + h]]);
        out.texts
            .push(([at[0], at[1] + h + 6.0], board.name.clone()));
        out.texts.push((
            [at[0], at[1] + h + 2.4],
            format!("{:.1} kVA", board.demand / 1000.0),
        ));
    }
    let circuits = circuit::all(snapshot);
    let mut lane = 0.0;
    for board in boards {
        let feeder = board
            .fed_by
            .and_then(|c| circuits.iter().find(|one| one.id == c));
        let ends = board
            .id
            .and_then(|id| place.get(&id))
            .zip(feeder.and_then(|c| c.panel).and_then(|p| place.get(&p)));
        let (Some((to, from)), Some(feeder)) = (ends, feeder) else {
            continue;
        };
        // Down or up in a lane of its own on the right of the feeding panel.
        let x = from[0] + PANEL[0] + 2.0 + lane;
        lane = if lane > 8.0 { 0.0 } else { lane + 1.5 };
        let (a, b) = (from[1] + PANEL[1] / 2.0, to[1] + 1.5);
        let side = if to[0] > x { to[0] } else { to[0] + PANEL[0] };
        out.lines.push([[from[0] + PANEL[0], a], [x, a]]);
        out.lines.push([[x, a], [x, b]]);
        out.lines.push([[x, b], [side, b]]);
        out.texts.push((
            [x + 1.0, b - 3.0],
            format!("{} mm2  {} A", feeder.wire, feeder.breaker),
        ));
    }
    taken.into_iter().fold(0.0, f64::max)
}
