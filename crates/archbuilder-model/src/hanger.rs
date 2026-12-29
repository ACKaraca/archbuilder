//! What holds the runs: hangers with a rod up to the structure above, hangers that several runs
//! beside each other share, and clamps where a riser passes a floor. Each carries a part of the
//! weight of its runs, which sizes its rods. All of it is derived from the runs.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use arc_base::{ObjectId, Result};
use arc_doc::Snapshot;
use arc_geom::Polyhedron;

use crate::floor::{FLOOR_SLOTS, Floor};
use crate::run::{self, Class, Derived, Domain, STEEP, Shape, distance, sweep};
use crate::types::{self, FLOOR};
use crate::{spatial, topo};

/// The rod of a hanger with nothing above it, in meters.
const LOOSE_ROD: f64 = 0.3;
/// The height and width of the channel of a shared hanger, in meters.
const CHANNEL: f64 = 0.041;
/// How far a channel goes past the runs on it, in meters.
const PAST: f64 = 0.05;
/// How far beside each other two runs may share a hanger, in meters.
const REACH: f64 = 3.0;
/// The least cosine between two runs that count as parallel.
const PARALLEL: f64 = 0.95;
/// Runs whose undersides differ by less lie on one channel, in meters.
const LEVEL: f64 = 0.02;
/// The stress a rod may carry, in N/m2: a quarter of the strength of 4.6 steel.
const STRESS: f64 = 100.0e6;
/// The threads of rods and their stress areas in mm2 (ISO 898-1).
const RODS: [(u32, f64); 5] = [(8, 36.6), (10, 58.0), (12, 84.3), (16, 157.0), (20, 245.0)];
/// The acceleration of gravity, in m/s2.
const GRAVITY: f64 = 9.81;
/// The most hangers of one document.
const MAX: usize = 100_000;

/// What holds a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HangerKind {
    /// A rod to the top of one run.
    Single,
    /// A channel on two rods under several runs.
    Shared,
    /// A clamp around a riser that stands on a floor.
    Clamp,
}

/// A rod: its foot and its length up to the structure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rod {
    /// The foot, in project coordinates.
    pub foot: [f64; 3],
    /// The length up to the underside of the floor above; a short one when there is none.
    pub length: f64,
}

/// One hanger.
#[derive(Debug, Clone, PartialEq)]
pub struct Hanger {
    /// What it is.
    pub kind: HangerKind,
    /// The runs it holds; the first one is the one it belongs to.
    pub runs: Vec<ObjectId>,
    /// Where it holds its first run: the top of the run, or the top of the floor for a clamp.
    pub point: [f64; 3],
    /// Its rods.
    pub rods: Vec<Rod>,
    /// Its channels, or the bars of a clamp, each from end to end along its middle.
    pub bars: Vec<[[f64; 3]; 2]>,
    /// The weight it carries, in newtons.
    pub load: f64,
    /// The weight on its most loaded rod, in newtons.
    pub rod_load: f64,
    /// The runs on it with their distance from its first run and their load.
    loads: Vec<(f64, f64)>,
}

impl Hanger {
    /// The thread of its rods in millimeters; `None` when the load asks for more than M20.
    #[must_use]
    pub fn thread(&self) -> Option<u32> {
        RODS.iter()
            .find(|(_, area)| self.rod_load <= area * 1.0e-6 * STRESS)
            .map(|(size, _)| *size)
    }

    /// The solids: rods, channels and bars.
    ///
    /// # Errors
    /// The solid kernel's errors.
    pub fn solids(&self) -> Result<Vec<Polyhedron>> {
        let half = f64::from(self.thread().unwrap_or(20)) / 2000.0;
        let square = |h: f64| [[-h, -h], [h, -h], [h, h], [-h, h]];
        let rods = self.rods.iter().map(|r| {
            let top = [r.foot[0], r.foot[1], r.foot[2] + r.length];
            sweep(&[r.foot, top], &square(half))
        });
        let bars = self.bars.iter().map(|b| sweep(b, &square(CHANNEL / 2.0)));
        rods.chain(bars).flatten().collect()
    }
}

/// The weight of a cubic meter of `material`, in kg.
fn density(material: &str) -> f64 {
    let name = material.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if has(&["pvc", "plast", "pp", "pe-", "pex", "hdpe"]) {
        1400.0
    } else if has(&["copper", "bakır"]) {
        8930.0
    } else if has(&["alum", "alüm"]) {
        2700.0
    } else {
        7850.0
    }
}

/// The weight of a meter of the run, in newtons: its walls, its insulation and lining, and what
/// is in it: water in a pipe that is not for gas or air, a full tray of cables.
///
/// The thickness of sheet metal follows the larger side, that of a pipe its diameter.
#[must_use]
pub fn weight(snapshot: &Snapshot, d: &Derived) -> f64 {
    let r = &d.run;
    let steel = density(
        &r.run_type
            .and_then(|id| spatial::get(snapshot, id))
            .and_then(|t| types::text(&t.values, types::run_type::MATERIAL).map(str::to_owned))
            .unwrap_or_default(),
    );
    let (w, h) = if r.shape == Shape::Round {
        (r.diameter, r.diameter)
    } else {
        (r.width, r.height)
    };
    let around = match r.shape {
        Shape::Round => std::f64::consts::PI * w,
        Shape::Oval => 2.0 * (w - h).abs() + std::f64::consts::PI * w.min(h),
        Shape::Rect | Shape::Ladder => 2.0 * (w + h),
    };
    let coat = |t: f64| (around + 4.0 * t) * t * 40.0;
    let mass = match r.domain {
        Domain::Duct => {
            let sheet = match w.max(h) {
                s if s <= 0.5 => 0.0006,
                s if s <= 1.0 => 0.0008,
                s if s <= 2.0 => 0.001,
                _ => 0.0012,
            };
            // A fifth more for flanges and stiffeners.
            1.2 * around * sheet * steel + coat(r.lining)
        }
        Domain::Pipe => {
            let wall = (0.0015 + 0.03 * w).min(w / 4.0);
            let clear = w - 2.0 * wall;
            let quarter = std::f64::consts::PI / 4.0;
            let dry = d
                .system
                .as_ref()
                .is_some_and(|s| matches!(s.class, Class::Gas | Class::Vent));
            let water = if dry {
                0.0
            } else {
                quarter * clear * clear * 1000.0
            };
            quarter * (w * w - clear * clear) * steel + water
        }
        // Cables weigh 2.8 N per meter and cm2 of the section they fill (EN 61537).
        Domain::Tray => (w + 2.0 * h) * 0.0015 * steel + w * h * 2.8e4 / GRAVITY,
        Domain::Conduit => around * 0.0015 * steel + 0.4 * w * w * 0.785 * 2.8e4 / GRAVITY,
    };
    (mass + coat(r.insulation)) * GRAVITY
}

/// A floor: its top, its underside and its outline.
type Slab = (f64, f64, Vec<[f64; 2]>);

fn slabs(snapshot: &Snapshot) -> Vec<Slab> {
    spatial::objects(snapshot, FLOOR)
        .into_iter()
        .filter(|o| !crate::phase::is_demolished(snapshot, o.id))
        .filter_map(|o| {
            let storey = spatial::get(snapshot, o.header.owner?)?;
            let floor = Floor::read(&o.values, FLOOR_SLOTS)?;
            let top = spatial::storey_elevation(snapshot, &storey) + floor.top_offset;
            let outline = floor.boundary_in(snapshot)?.loops.first()?.clone();
            Some((top, top - floor.thickness, outline))
        })
        .collect()
}

/// The length from `top` at `at` up to the underside of the next floor.
fn rod_above(slabs: &[Slab], at: [f64; 2], top: f64) -> f64 {
    let above = slabs
        .iter()
        .filter(|(_, under, outline)| *under > top && topo::contains(outline, at))
        .map(|(_, under, _)| under - top)
        .fold(f64::INFINITY, f64::min);
    if above.is_finite() { above } else { LOOSE_ROD }
}

/// A run held by a hanger: which hanger, how far along the run, and which of its loads.
type Held = (usize, f64, usize);

/// The hangers while they are placed.
struct Placing<'a> {
    runs: &'a [Derived],
    slabs: Vec<Slab>,
    out: Vec<Hanger>,
    held: Vec<Vec<Held>>,
}

/// A run beside the one a shared hanger belongs to.
struct Beside {
    run: usize,
    /// The distance to the left of the first run.
    off: f64,
    /// The distance along its own path.
    along: f64,
    /// The height of its centerline.
    z: f64,
}

impl Placing<'_> {
    fn single(&mut self, k: usize, (p, along): ([f64; 3], f64)) {
        let Some(d) = self.runs.get(k) else { return };
        let point = [p[0], p[1], p[2] + d.base + d.run.outer().1 / 2.0];
        let rod = Rod {
            foot: point,
            length: rod_above(&self.slabs, [p[0], p[1]], point[2]),
        };
        self.push(
            Hanger {
                kind: HangerKind::Single,
                runs: vec![d.id],
                point,
                rods: vec![rod],
                bars: Vec::new(),
                load: 0.0,
                rod_load: 0.0,
                loads: vec![(0.0, 0.0)],
            },
            &[(k, along)],
        );
    }

    fn push(&mut self, hanger: Hanger, held: &[(usize, f64)]) {
        if self.out.len() >= MAX {
            return;
        }
        for (place, (k, along)) in held.iter().enumerate() {
            if let Some(list) = self.held.get_mut(*k) {
                list.push((self.out.len(), *along, place));
            }
        }
        self.out.push(hanger);
    }

    /// The runs of `group` that pass beside `p` in the direction `dir` of the first run.
    fn beside(&self, group: &[usize], first: usize, p: [f64; 3], dir: [f64; 2]) -> Vec<Beside> {
        let left = [-dir[1], dir[0]];
        group
            .iter()
            .filter(|k| **k != first)
            .filter_map(|k| {
                let d = self.runs.get(*k)?;
                let mut before = 0.0;
                let mut best: Option<Beside> = None;
                for w in d.run.path.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    let start = before;
                    let length = distance(a, b);
                    before += length;
                    let v = [b[0] - a[0], b[1] - a[1]];
                    let flat = v[0].hypot(v[1]);
                    if flat < 1.0e-6 || (b[2] - a[2]).abs() > STEEP * length {
                        continue;
                    }
                    let level = v[0] * dir[0] + v[1] * dir[1];
                    if (level / flat).abs() < PARALLEL {
                        continue;
                    }
                    // Where it passes the line across the first run at `p`.
                    let t = ((p[0] - a[0]) * dir[0] + (p[1] - a[1]) * dir[1]) / level;
                    if !(0.0..=1.0).contains(&t) {
                        continue;
                    }
                    let q = [a[0] + v[0] * t, a[1] + v[1] * t];
                    let off = (q[0] - p[0]) * left[0] + (q[1] - p[1]) * left[1];
                    if off.abs() <= REACH && best.as_ref().is_none_or(|o| off.abs() < o.off.abs()) {
                        best = Some(Beside {
                            run: *k,
                            off,
                            along: start + length * t,
                            z: a[2] + (b[2] - a[2]) * t + d.base,
                        });
                    }
                }
                best
            })
            .collect()
    }

    /// The hanger of run `first` at `place` with the runs of `group` beside it.
    fn shared(&mut self, group: &[usize], first: usize, place: ([f64; 3], f64, usize)) {
        let (p, along, segment) = place;
        let Some(d) = self.runs.get(first) else {
            return;
        };
        let Some([a, b]) = d.run.path.get(segment..segment + 2) else {
            return;
        };
        let flat = (b[0] - a[0]).hypot(b[1] - a[1]);
        if flat < 1.0e-6 {
            return;
        }
        let dir = [(b[0] - a[0]) / flat, (b[1] - a[1]) / flat];
        let mut on = self.beside(group, first, p, dir);
        if on.is_empty() {
            return self.single(first, (p, along));
        }
        on.insert(
            0,
            Beside {
                run: first,
                off: 0.0,
                along,
                z: p[2] + d.base,
            },
        );
        let at = |off: f64, z: f64| [p[0] - dir[1] * off, p[1] + dir[0] * off, z];
        let (mut low, mut high, mut top) = (f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut under: Vec<f64> = Vec::new();
        for one in &on {
            let Some(r) = self.runs.get(one.run) else {
                continue;
            };
            let (w, h) = r.run.outer();
            low = low.min(one.off - w / 2.0);
            high = high.max(one.off + w / 2.0);
            top = top.max(one.z + h / 2.0);
            under.push(one.z - h / 2.0);
        }
        (low, high) = (low - PAST, high + PAST);
        under.sort_by(f64::total_cmp);
        under.dedup_by(|x, y| (*x - *y).abs() < LEVEL);
        let bars: Vec<[[f64; 3]; 2]> = under
            .iter()
            .map(|z| {
                let z = z - CHANNEL / 2.0;
                [at(low, z), at(high, z)]
            })
            .collect();
        let foot = under.first().copied().unwrap_or(top) - CHANNEL;
        let rods = [low, high]
            .map(|off| {
                let at = at(off, foot);
                Rod {
                    foot: at,
                    length: top - foot + rod_above(&self.slabs, [at[0], at[1]], top),
                }
            })
            .to_vec();
        let hanger = Hanger {
            kind: HangerKind::Shared,
            runs: on
                .iter()
                .filter_map(|o| self.runs.get(o.run))
                .map(|r| r.id)
                .collect(),
            point: at(0.0, p[2] + d.base + d.run.outer().1 / 2.0),
            rods,
            bars,
            load: 0.0,
            rod_load: 0.0,
            // Measured from the left rod, as a part of the span.
            loads: on
                .iter()
                .map(|o| ((o.off - low) / (high - low), 0.0))
                .collect(),
        };
        let held: Vec<(usize, f64)> = on.iter().map(|o| (o.run, o.along)).collect();
        self.push(hanger, &held);
    }

    /// The clamps of the risers of run `k`: one on every floor it passes.
    fn clamps(&mut self, k: usize) {
        let Some(d) = self.runs.get(k) else { return };
        let mut before = 0.0;
        let mut found = Vec::new();
        for w in d.run.path.windows(2) {
            let length = distance(w[0], w[1]);
            let start = before;
            before += length;
            let rise = w[1][2] - w[0][2];
            if rise.abs() <= STEEP * length {
                continue;
            }
            for (top, _, outline) in &self.slabs {
                let t = (top - d.base - w[0][2]) / rise;
                let at = [
                    w[0][0] + (w[1][0] - w[0][0]) * t,
                    w[0][1] + (w[1][1] - w[0][1]) * t,
                ];
                if !(0.0..=1.0).contains(&t) || !topo::contains(outline, at) {
                    continue;
                }
                let (w, h) = d.run.outer();
                let (half, z) = (w.max(h) / 2.0, top + CHANNEL / 2.0);
                let bar = |side: f64| {
                    let y = at[1] + side * (half + CHANNEL / 2.0);
                    [[at[0] - half - 0.1, y, z], [at[0] + half + 0.1, y, z]]
                };
                let hanger = Hanger {
                    kind: HangerKind::Clamp,
                    runs: vec![d.id],
                    point: [at[0], at[1], *top],
                    rods: Vec::new(),
                    bars: vec![bar(-1.0), bar(1.0)],
                    load: 0.0,
                    rod_load: 0.0,
                    loads: vec![(0.0, 0.0)],
                };
                found.push((hanger, start + length * t));
            }
        }
        for (hanger, along) in found {
            self.push(hanger, &[(k, along)]);
        }
    }

    /// Gives every hanger the weight of its runs from half way to the hangers beside it.
    fn carry(&mut self, snapshot: &Snapshot) {
        for (d, held) in self.runs.iter().zip(&mut self.held) {
            held.sort_by(|a, b| a.1.total_cmp(&b.1));
            let weight = weight(snapshot, d);
            let whole = d.run.length();
            for (i, (at, along, place)) in held.iter().enumerate() {
                let half = |other: Option<&Held>, end: f64| {
                    other.map_or(end, |o| f64::midpoint(o.1, *along))
                };
                let from = half(i.checked_sub(1).and_then(|i| held.get(i)), 0.0);
                let to = half(held.get(i + 1), whole);
                if let Some(load) = self.out.get_mut(*at).and_then(|h| h.loads.get_mut(*place)) {
                    load.1 += weight * (to - from);
                }
            }
        }
        for h in &mut self.out {
            h.load = h.loads.iter().map(|l| l.1).sum();
            h.rod_load = match h.kind {
                HangerKind::Clamp => 0.0,
                HangerKind::Single => h.load,
                HangerKind::Shared => {
                    let right: f64 = h.loads.iter().map(|(t, n)| t * n).sum();
                    right.max(h.load - right)
                }
            };
        }
    }
}

fn derive(snapshot: &Snapshot) -> Vec<Hanger> {
    let mut runs = run::all(snapshot);
    runs.retain(|d| !crate::phase::is_demolished(snapshot, d.id));
    if runs.iter().all(|d| d.run.hanger_spacing < 0.1) {
        return Vec::new();
    }
    let mut placing = Placing {
        runs: &runs,
        slabs: slabs(snapshot),
        out: Vec::new(),
        held: vec![Vec::new(); runs.len()],
    };
    let mut groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (k, d) in runs.iter().enumerate() {
        if let Some(name) = d.run.hanger_group.as_deref() {
            groups.entry(name).or_default().push(k);
        }
    }
    // The runs of a group with a spacing place the shared hangers, one after the other: where a
    // run is held by those before it, it places none.
    for group in groups.values() {
        for k in group {
            let Some(d) = runs.get(*k) else { continue };
            for place in d.run.hangers() {
                let near = 0.75 * d.run.hanger_spacing;
                let held = placing
                    .held
                    .get(*k)
                    .is_some_and(|h| h.iter().any(|(_, at, _)| (at - place.1).abs() < near));
                if !held {
                    placing.shared(group, *k, place);
                }
            }
        }
    }
    for (k, d) in runs.iter().enumerate() {
        if d.run.hanger_group.is_none() {
            for (p, along, _) in d.run.hangers() {
                placing.single(k, (p, along));
            }
        }
        if d.run.hanger_spacing >= 0.1 {
            placing.clamps(k);
        }
    }
    placing.carry(snapshot);
    placing.out
}

/// The hangers of the last snapshot asked about.
static CACHE: Mutex<Option<(Snapshot, Arc<Vec<Hanger>>)>> = Mutex::new(None);

/// Every hanger of the document.
#[must_use]
pub fn hangers(snapshot: &Snapshot) -> Arc<Vec<Hanger>> {
    if let Ok(guard) = CACHE.lock()
        && let Some((cached, found)) = guard.as_ref()
        && cached.ptr_eq(snapshot)
    {
        return Arc::clone(found);
    }
    let found = Arc::new(derive(snapshot));
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some((snapshot.clone(), Arc::clone(&found)));
    }
    found
}

/// The hangers that belong to the run `id`; a shared one belongs to its first run.
#[must_use]
pub fn of_run(snapshot: &Snapshot, id: ObjectId) -> Vec<Hanger> {
    hangers(snapshot)
        .iter()
        .filter(|h| h.runs.first() == Some(&id))
        .cloned()
        .collect()
}

/// The solids of the hangers that belong to the run `id`.
///
/// # Errors
/// The solid kernel's errors.
pub fn solids(snapshot: &Snapshot, id: ObjectId) -> Result<Vec<Polyhedron>> {
    let mut out = Vec::new();
    for hanger in of_run(snapshot, id) {
        out.extend(hanger.solids()?);
    }
    Ok(out)
}

/// Equal hangers.
#[derive(Debug, Clone, PartialEq)]
pub struct Position {
    /// The mark, `H3`.
    pub mark: String,
    /// One of them.
    pub hanger: Hanger,
    /// The largest load of one of them, in newtons.
    pub load: f64,
    /// How many there are.
    pub count: usize,
    /// The runs they hold.
    pub runs: Vec<ObjectId>,
}

/// The hangers by what they are, their thread, the length of their rods and of their bars, both
/// to the centimeter.
#[must_use]
pub fn positions(snapshot: &Snapshot) -> Vec<Position> {
    #[allow(clippy::cast_possible_truncation, reason = "lengths are a few meters")]
    let cm = |v: f64| (v * 100.0).round() as i64;
    let mut found: BTreeMap<_, Position> = BTreeMap::new();
    for h in hangers(snapshot).iter() {
        let key = (
            h.kind,
            h.thread().unwrap_or(u32::MAX),
            h.rods.iter().map(|r| cm(r.length)).collect::<Vec<_>>(),
            h.bars
                .iter()
                .map(|b| cm(distance(b[0], b[1])))
                .collect::<Vec<_>>(),
        );
        let position = found.entry(key).or_insert_with(|| Position {
            mark: String::new(),
            hanger: h.clone(),
            load: 0.0,
            count: 0,
            runs: Vec::new(),
        });
        position.count += 1;
        position.load = position.load.max(h.load);
        for id in &h.runs {
            if !position.runs.contains(id) {
                position.runs.push(*id);
            }
        }
    }
    found
        .into_values()
        .zip(1..)
        .map(|(mut p, n)| {
            p.mark = format!("H{n}");
            p
        })
        .collect()
}
