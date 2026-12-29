//! Walls and floors divided into precast panels.
//!
//! An element keeps only how it is divided, as text; the panels, their joints, masses, lifting
//! anchors and marks are worked out from it and never stored.
//!
//! - A wall is divided along its length into panels of about equal length, with the joints kept
//!   clear of the openings where the longest panel allows it.
//! - A floor is divided into strips of one width, the last one cut to what is left. The strips
//!   run over the shorter side of the floor and are parted over the walls and beams that carry
//!   them where they are longer than a panel may be.
//! - A panel has the concrete layers of its host and what lies between them, or is of
//!   cross-laminated timber ([`crate::clt`]) where its lamellas are given.
// shortcut: arc, leaning and sketched curved walls and sloped floors are not divided; add them
// when a project casts such panels.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};
use arc_geom::{BooleanOp, Region};
use serde::{Deserialize, Serialize};

use crate::clt::{self, Layup, What};
use crate::element_type::Layer;
use crate::formwork::{combined, layers};
use crate::material::{Class, Library, Material};
use crate::types::{self, BEAM, FLOOR, WALL};
use crate::wall::{Profile, Wall};
use crate::{bodies, cleanup, insert, phase, spatial, structural, timber};

type P = [f64; 2];

/// The longest text an element keeps for its division, in bytes.
pub const MAX_BYTES: u64 = 256;
/// The range of the width and the length of a panel, in meters.
pub const SIZE_RANGE: (f64, f64) = (0.3, 20.0);
/// The range of the width of a joint, in meters.
pub const JOINT_RANGE: (f64, f64) = (0.0, 0.1);
/// The capacities lifting anchors are made for, in kilograms.
pub const ANCHORS: [f64; 7] = [1300.0, 2500.0, 5000.0, 7500.0, 10_000.0, 15_000.0, 20_000.0];
/// The most panels of one element.
const MOST: usize = 2000;
/// How far a joint stays from an opening, in meters.
const CLEAR: f64 = 0.3;
/// The shortest stretch a wall or a strip is parted into, in meters.
const SHORTEST: f64 = 0.6;
/// How far the top of a wall or beam may be from the underside of a floor it carries, in meters.
const BEARS: f64 = 0.35;
/// What the anchors take on top of the mass: the swing of the crane and ropes at 60 degrees.
const LIFTING: f64 = 1.3 * 1.16;
/// The density of concrete whose material says nothing, in kilograms per cubic meter.
const CONCRETE: f64 = 2400.0;
/// Closer than this is the same place, in meters.
const NEAR: f64 = 0.001;

/// How an element is divided.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// The longest panel along a wall, or the width of the strips of a floor, in meters.
    pub width: f64,
    /// The longest strip of a floor, in meters.
    pub length: f64,
    /// The width of the joints, in meters.
    pub joint: f64,
    /// Whether the strips of a floor run over its longer side instead.
    #[serde(default)]
    pub turned: bool,
    /// The lamellas of panels of cross-laminated timber; none for precast concrete.
    #[serde(default, skip_serializing_if = "Layup::is_none")]
    pub lamellas: Layup,
}

impl Rules {
    /// Whether every size is in its range.
    #[must_use]
    pub fn valid(&self) -> bool {
        let size = SIZE_RANGE.0..=SIZE_RANGE.1;
        size.contains(&self.width)
            && size.contains(&self.length)
            && (JOINT_RANGE.0..=JOINT_RANGE.1).contains(&self.joint)
            && self.lamellas.valid()
    }
}

/// How the wall or floor `object` is divided; `None` when it is cast in place.
#[must_use]
pub fn of(snapshot: &Snapshot, object: &Object) -> Option<Rules> {
    let at = match spatial::type_of(snapshot, object.id).as_deref() {
        Some(WALL) => types::wall::PRECAST,
        Some(FLOOR) => types::floor::PRECAST,
        _ => return None,
    };
    let kept: Rules = serde_json::from_str(types::text(&object.values, at)?).ok()?;
    kept.valid().then_some(kept)
}

/// A panel. Its outline, openings and anchors are measured from its lower left corner: along the
/// baseline and up for a wall, along and across the strip for a floor.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    /// The wall or the floor.
    pub host: ObjectId,
    /// Its storey.
    pub storey: Option<ObjectId>,
    /// Whether it is of a wall.
    pub wall: bool,
    /// The length and the height or width, in meters.
    pub size: P,
    /// The outline.
    pub outline: Vec<P>,
    /// The openings inside it.
    pub holes: Vec<Vec<P>>,
    /// The thickness, in meters.
    pub thickness: f64,
    /// The area without the openings, in square meters.
    pub area: f64,
    /// The mass, in kilograms.
    pub mass: f64,
    /// The concrete or the timber.
    pub concrete: String,
    /// Its lamellas; none for concrete.
    pub lamellas: Layup,
    /// The longest way between what carries it, or the height of a wall, in meters.
    pub span: f64,
    /// The mass of what else the floor has on and under it, in kilograms on a square meter.
    pub above: f64,
    /// Where the lifting anchors are: two on the top edge of a wall panel, four in a floor panel.
    pub lifts: Vec<P>,
    /// What one anchor has to carry, in kilograms: two of them carry the panel.
    pub load: f64,
    /// The outline in plan.
    pub plan: Vec<P>,
}

impl Panel {
    /// The smallest anchor that carries the panel; `None` when none does.
    #[must_use]
    pub fn anchor(&self) -> Option<f64> {
        ANCHORS.into_iter().find(|a| *a >= self.load)
    }

    /// Whether it is of timber and larger than such panels are made.
    #[must_use]
    pub fn too_large(&self) -> bool {
        let [a, b] = self.size;
        let [long, short] = crate::clt::BILLET;
        !self.lamellas.is_none() && (a.max(b) > long + NEAR || a.min(b) > short + NEAR)
    }

    /// How much of a panel of timber is used, the most first: of a floor under `live` newtons on
    /// a square meter, of a wall under `load` newtons on a meter. Empty for concrete.
    #[must_use]
    pub fn uses(&self, live: f64, load: f64) -> Vec<(What, f64)> {
        if self.lamellas.is_none() || self.area <= 0.0 {
            return Vec::new();
        }
        let mut out = if self.wall {
            vec![clt::wall(&self.lamellas, self.span, load)]
        } else {
            let dead = self.above * 9.81;
            clt::floor(&self.lamellas, self.span, self.mass / self.area, dead, live).to_vec()
        };
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out
    }

    /// What equal panels have in common.
    fn key(&self) -> String {
        let ring = |r: &Vec<P>| -> Vec<[i64; 2]> { r.iter().map(|p| p.map(mm)).collect() };
        let holes: Vec<_> = self.holes.iter().map(ring).collect();
        format!(
            "{:?}{holes:?}{}{}{}",
            ring(&self.outline),
            mm(self.thickness),
            self.concrete,
            self.lamellas
        )
    }
}

#[allow(clippy::cast_possible_truncation, reason = "a panel is a few meters")]
fn mm(v: f64) -> i64 {
    (v * 1000.0).round() as i64
}

/// Equal panels under one mark.
#[derive(Debug, Clone)]
pub struct Piece {
    /// The mark: `W1` and up for walls, `S1` and up for floors.
    pub mark: String,
    /// The panels, storey by storey.
    pub panels: Vec<Panel>,
}

/// The precast panels of a project.
#[derive(Debug, Clone, Default)]
pub struct Precast {
    /// The panels by their marks.
    pub pieces: Vec<Piece>,
    /// The elements that are marked as precast and cannot be divided.
    pub skipped: Vec<ObjectId>,
}

/// The precast panels of the project.
#[must_use]
pub fn of_project(snapshot: &Snapshot) -> Precast {
    let mut out = Precast::default();
    for (key, letter) in [(WALL, 'W'), (FLOOR, 'S')] {
        let mut found: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let first = out.pieces.len();
        for object in spatial::objects(snapshot, key) {
            if of(snapshot, &object).is_none() || phase::is_demolished(snapshot, object.id) {
                continue;
            }
            let panels = panels(snapshot, &object);
            if panels.is_empty() {
                out.skipped.push(object.id);
            }
            for panel in panels {
                let next = out.pieces.len();
                let at = *found.entry(panel.key()).or_insert(next);
                if at == next {
                    out.pieces.push(Piece {
                        mark: format!("{letter}{}", next - first + 1),
                        panels: Vec::new(),
                    });
                }
                if let Some(piece) = out.pieces.get_mut(at) {
                    piece.panels.push(panel);
                }
            }
        }
    }
    out
}

/// The panels of the wall or floor `object`; none when it is cast in place or cannot be divided.
#[must_use]
pub fn panels(snapshot: &Snapshot, object: &Object) -> Vec<Panel> {
    let Some(rules) = of(snapshot, object) else {
        return Vec::new();
    };
    let is_wall = spatial::type_of(snapshot, object.id).as_deref() == Some(WALL);
    let made = if is_wall {
        wall_panels(snapshot, object, &rules)
    } else {
        floor_panels(snapshot, object, &rules)
    };
    made.unwrap_or_default()
}

/// What a panel is cast of.
struct Cast {
    /// Where it starts below the first face of the layers.
    from: f64,
    thickness: f64,
    /// The mass of a square meter.
    mass: f64,
    concrete: String,
    lamellas: Layup,
    /// The mass of a square meter of the other layers.
    above: f64,
}

/// The panel of `lamellas` in the layers `layers`, whose thicknesses add up to `whole`: from the
/// first face of their timber, or in their middle when they have none.
fn timber_of(library: &Library, layers: &[Layer], whole: f64, lamellas: Layup) -> Cast {
    let thickness = lamellas.thickness();
    let mut at = 0.0;
    let mut found: Option<(f64, String, f64)> = None;
    let mut above = 0.0;
    for layer in layers {
        let own = library.get(&layer.material).cloned();
        let own = own.unwrap_or_else(|| Material::guess(&layer.material));
        if found.is_none() && own.class == Class::Wood {
            found = Some((at, layer.material.clone(), own.density));
        } else {
            above += own.density * layer.thickness;
        }
        at += layer.thickness;
    }
    let none = found.is_none();
    let (from, concrete, density) =
        found.unwrap_or_else(|| ((whole - thickness) / 2.0, String::new(), 0.0));
    Cast {
        from,
        thickness,
        mass: thickness * if density > 0.0 { density } else { clt::DENSITY },
        concrete,
        lamellas,
        above: if none { 0.0 } else { above },
    }
}

/// The concrete among `layers`, whose thicknesses add up to `whole`, with what lies between.
fn cast(library: &Library, layers: &[Layer], whole: f64) -> Option<Cast> {
    let material = |l: &Layer| {
        library
            .get(&l.material)
            .cloned()
            .unwrap_or_else(|| Material::guess(&l.material))
    };
    let read: Vec<(Material, &Layer)> = layers.iter().map(|l| (material(l), l)).collect();
    if read.iter().all(|(m, _)| m.class == Class::Generic) {
        return Some(Cast {
            from: 0.0,
            thickness: whole,
            mass: whole * CONCRETE,
            concrete: String::new(),
            lamellas: Layup::default(),
            above: 0.0,
        });
    }
    let is = |(m, l): &(Material, &Layer)| m.class == Class::Concrete && l.thickness > 0.0;
    let first = read.iter().position(is)?;
    let last = read.iter().rposition(is)?;
    let thick = |r: &[(Material, &Layer)]| r.iter().map(|(_, l)| l.thickness).sum::<f64>();
    let within = read.get(first..=last)?;
    Some(Cast {
        from: thick(read.get(..first)?),
        thickness: thick(within),
        mass: within.iter().map(|(m, l)| m.density * l.thickness).sum(),
        concrete: read.get(first)?.1.material.clone(),
        lamellas: Layup::default(),
        above: 0.0,
    })
}

/// Where the stretch from `lo` to `hi` is parted so that no part is longer than `most`: at the
/// last of `over` within reach, else in parts of about equal length outside `clear`.
fn cuts([lo, hi]: P, most: f64, clear: &[P], over: &[f64]) -> Vec<f64> {
    let mut out = Vec::new();
    let mut at = lo;
    while hi - at > most + NEAR && out.len() < MOST {
        let left = hi - at;
        let goal = at + left / (left / most - NEAR).ceil().max(2.0);
        let fits = |s: f64| {
            let free = !clear.iter().any(|c| s > c[0] + NEAR && s < c[1] - NEAR);
            free && s >= at + SHORTEST && s <= at + most + NEAR && s <= hi - SHORTEST
        };
        let carried = over.iter().copied().filter(|s| fits(*s));
        let next = carried.max_by(f64::total_cmp).or_else(|| {
            std::iter::once(goal)
                .chain(clear.iter().flatten().copied())
                .filter(|s| fits(*s))
                .min_by(|a, b| (a - goal).abs().total_cmp(&(b - goal).abs()))
        });
        at = next.unwrap_or(goal);
        out.push(at);
    }
    out
}

/// The parts of `ends` between `cuts`, with joints of `joint` around them.
fn parts([lo, hi]: P, cuts: &[f64], joint: f64) -> Vec<P> {
    let stops: Vec<f64> = std::iter::once(lo)
        .chain(cuts.iter().copied())
        .chain([hi])
        .collect();
    let last = stops.len().saturating_sub(2);
    stops
        .windows(2)
        .enumerate()
        .map(|(k, w)| {
            let half = joint / 2.0;
            [
                w[0] + if k == 0 { 0.0 } else { half },
                w[1] - if k == last { 0.0 } else { half },
            ]
        })
        .collect()
}

fn rectangle([a, z]: P, [low, high]: P) -> Vec<P> {
    vec![[a, low], [z, low], [z, high], [a, high]]
}

fn bounds(ring: &[P]) -> (P, P) {
    ring.iter()
        .fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        })
}

/// The panels `region` is cut into by the rectangle `cell`, with their corners in it.
fn cut_out(region: &Region, cell: &[P], host: ObjectId) -> Vec<(P, Panel)> {
    let shared =
        bodies::region(cell).and_then(|cell| combined(region, &cell, BooleanOp::Intersection));
    let Some(shared) = shared else {
        return Vec::new();
    };
    let own = |ring: &[P], at: P| -> Vec<P> {
        ring.iter().map(|p| [p[0] - at[0], p[1] - at[1]]).collect()
    };
    cleanup::flatten_parts(&shared)
        .into_iter()
        .filter_map(|(outer, holes)| {
            let (lo, hi) = bounds(&outer);
            let size = [hi[0] - lo[0], hi[1] - lo[1]];
            // What is thinner than a joint is no panel.
            (size[0].min(size[1]) > 0.05).then(|| {
                let area = |r: &[P]| crate::floor::signed_area(r).abs();
                let panel = Panel {
                    host,
                    storey: None,
                    wall: false,
                    size,
                    area: area(&outer) - holes.iter().map(|h| area(h)).sum::<f64>(),
                    outline: own(&outer, lo),
                    holes: holes.iter().map(|h| own(h, lo)).collect(),
                    thickness: 0.0,
                    mass: 0.0,
                    concrete: String::new(),
                    lamellas: Layup::default(),
                    span: size[1],
                    above: 0.0,
                    lifts: Vec::new(),
                    load: 0.0,
                    plan: Vec::new(),
                };
                (lo, panel)
            })
        })
        .collect()
}

/// The middle of the mass of a panel.
fn middle(panel: &Panel) -> P {
    let mut sum = [0.0; 3];
    for (k, ring) in std::iter::once(&panel.outline)
        .chain(&panel.holes)
        .enumerate()
    {
        let turn = crate::floor::signed_area(ring).signum() * if k == 0 { 1.0 } else { -1.0 };
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let cross = (a[0] * b[1] - b[0] * a[1]) * turn;
            sum[0] += cross / 2.0;
            sum[1] += (a[0] + b[0]) * cross / 6.0;
            sum[2] += (a[1] + b[1]) * cross / 6.0;
        }
    }
    if sum[0] > 0.0 {
        [sum[1] / sum[0], sum[2] / sum[0]]
    } else {
        panel.size.map(|s| s / 2.0)
    }
}

/// How high the outline of a wall panel reaches at `x`.
fn top_at(outline: &[P], x: f64) -> f64 {
    outline
        .iter()
        .zip(outline.iter().cycle().skip(1))
        .filter(|(a, b)| (a[0] - b[0]).abs() > NEAR && (a[0] - x) * (b[0] - x) <= 0.0)
        .map(|(a, b)| a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]))
        .fold(0.0, f64::max)
}

impl Panel {
    /// The panel of `host` cast as `cast` says, with its anchors: a fifth of the length from the
    /// ends, evenly around the middle of its mass.
    fn finished(mut self, host: &Object, cast: &Cast, wall: bool) -> Self {
        self.storey = host.header.owner;
        self.wall = wall;
        self.thickness = cast.thickness;
        self.concrete.clone_from(&cast.concrete);
        self.lamellas = cast.lamellas;
        self.above = cast.above;
        self.mass = cast.mass * self.area;
        self.load = self.mass * LIFTING / 2.0;
        let mid = middle(&self);
        let away = [0, 1].map(|k: usize| {
            let room = mid[k].min(self.size[k] - mid[k]);
            (self.size[k] * 0.293).min(room * 0.8)
        });
        self.lifts = if wall {
            [-away[0], away[0]]
                .map(|d| [mid[0] + d, top_at(&self.outline, mid[0] + d)])
                .to_vec()
        } else {
            [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
                .map(|s| [mid[0] + s[0] * away[0], mid[1] + s[1] * away[1]])
                .to_vec()
        };
        self
    }
}

/// What the panels of `object`, `whole` thick, are of.
fn made_of(snapshot: &Snapshot, object: &Object, rules: &Rules, whole: f64) -> Option<Cast> {
    let (library, layers) = (Library::of(snapshot), layers(snapshot, object));
    if rules.lamellas.is_none() {
        cast(&library, &layers, whole)
    } else {
        Some(timber_of(&library, &layers, whole, rules.lamellas))
    }
}

/// The longest way between the supports `over` of a strip from `lo` to `hi`. An end with no support
/// near it hangs free and counts twice, which gives the moment of a strip on two supports.
fn way([lo, hi]: P, over: &[f64]) -> f64 {
    let near = |s: &&f64| **s > lo - BEARS && **s < hi + BEARS;
    let mut on: Vec<f64> = over.iter().filter(near).copied().collect();
    on.sort_by(f64::total_cmp);
    let (Some(first), Some(last)) = (on.first(), on.last()) else {
        return hi - lo;
    };
    if on.len() == 1 || last - first < SHORTEST {
        // Carried in one line only: the other end is taken as carried by what is not modeled.
        return hi - lo;
    }
    let free = [first - lo, hi - last].into_iter();
    let free = free.filter(|f| *f > BEARS).map(|f| 2.0 * f);
    let between = on.windows(2).map(|w| w[1] - w[0]);
    between.chain(free).fold(0.0, f64::max)
}

fn wall_panels(snapshot: &Snapshot, object: &Object, rules: &Rules) -> Option<Vec<Panel>> {
    let wall = Wall::of(snapshot, object)?;
    if wall.leans() || wall.is_arc() || crate::curtain::Derived::of(snapshot, object).is_some() {
        return None;
    }
    let base = structural::level_of(snapshot, object)? + wall.base_offset;
    let cast = made_of(snapshot, object, rules, wall.thickness)?;
    let openings = insert::openings_of(snapshot, object.id);
    let (mut region, ends) = if let Some(profile) = Profile::of(&object.values) {
        let (outer, holes) = profile.loops.split_first()?;
        let (lo, hi) = bounds(outer);
        let region = holes
            .iter()
            .filter_map(|h| bodies::region(h))
            .try_fold(bodies::region(outer)?, |rest, hole| {
                combined(&rest, &hole, BooleanOp::Difference)
            })?;
        (region, [lo[0], hi[0]])
    } else {
        // At a corner one precast wall runs through and the other stops at it.
        let beside: Vec<ObjectId> = object.header.owner.map_or_else(Vec::new, |storey| {
            let walls = spatial::children(snapshot, WALL, storey);
            let cast = walls.iter().filter(|w| of(snapshot, w).is_some());
            cast.map(|w| w.id).collect()
        });
        let [before, after] = timber::reach(snapshot, object, &wall, &beside);
        let ends = [-before, wall.length() + after];
        let mut ring = vec![[ends[1], 0.0], [ends[0], 0.0]];
        ring.reverse();
        let top = timber::top_of(snapshot, object, &wall, base, ends);
        ring.extend(top.iter().rev().flat_map(|[a, z]| [*z, *a]));
        ring.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < NEAR);
        (bodies::region(&ring)?, ends)
    };
    let mut clear = Vec::new();
    for item in &openings {
        let (a, z) = item.extent();
        clear.push([a - CLEAR, z + CLEAR]);
        let hole = rectangle([a, z], [item.sill, item.sill + item.height]);
        region = combined(&region, &bodies::region(&hole)?, BooleanOp::Difference)?;
    }
    let (_, outside) = wall.extent();
    let across = [outside - cast.from - cast.thickness, outside - cast.from];
    let t = wall.tangent_at(0.0);
    let at = |s: f64, side: f64| {
        let p = wall.point_at(0.0);
        [p[0] + t[0] * s - t[1] * side, p[1] + t[1] * s + t[0] * side]
    };
    let high = 1000.0;
    let mut out = Vec::new();
    for cell in parts(ends, &cuts(ends, rules.width, &clear, &[]), rules.joint) {
        for (corner, panel) in cut_out(&region, &rectangle(cell, [-high, high]), object.id) {
            let mut panel = panel.finished(object, &cast, true);
            let to = corner[0] + panel.size[0];
            panel.plan = vec![
                at(corner[0], across[0]),
                at(to, across[0]),
                at(to, across[1]),
                at(corner[0], across[1]),
            ];
            out.push(panel);
        }
    }
    Some(out)
}

/// The axes in plan of the walls and beams whose top is at about the elevation `z`.
fn carriers(snapshot: &Snapshot, z: f64) -> Vec<[P; 2]> {
    let mut out = Vec::new();
    for object in spatial::objects(snapshot, WALL) {
        let (Some(wall), Some(level)) = (
            Wall::of(snapshot, &object),
            structural::level_of(snapshot, &object),
        ) else {
            continue;
        };
        if (level + wall.base_offset + wall.height - z).abs() < BEARS && !wall.is_arc() {
            out.push([wall.point_at(0.0), wall.point_at(wall.length())]);
        }
    }
    for object in spatial::objects(snapshot, BEAM) {
        let Some(body) = structural::plain_body(snapshot, &object) else {
            continue;
        };
        if (body.z.1 - z).abs() < BEARS {
            let (a, b, _) = body.frame;
            out.push([[a.x, a.y], [b.x, b.y]]);
        }
    }
    out
}

fn floor_panels(snapshot: &Snapshot, object: &Object, rules: &Rules) -> Option<Vec<Panel>> {
    let clean = cleanup::clean_floor(snapshot, object)?;
    if clean.slope.is_some() {
        return None;
    }
    let cast = made_of(snapshot, object, rules, clean.thickness)?;
    // Along the longest edge, or square to it, whichever is the shorter way over the floor.
    let rings: Vec<Vec<P>> = cleanup::flatten_parts(&clean.faceted)
        .into_iter()
        .flat_map(|(outer, holes)| std::iter::once(outer).chain(holes))
        .collect();
    let edges = rings
        .iter()
        .flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)));
    let long = |(a, b): &(&P, &P)| (b[0] - a[0]).hypot(b[1] - a[1]);
    let longest = edges.max_by(|a, b| long(a).total_cmp(&long(b)))?;
    let length = long(&longest);
    let mut u = [
        (longest.1[0] - longest.0[0]) / length,
        (longest.1[1] - longest.0[1]) / length,
    ];
    let turned = |p: P, u: P| [p[0] * u[0] + p[1] * u[1], p[1] * u[0] - p[0] * u[1]];
    let span = |u: P| {
        let all: Vec<P> = rings.iter().flatten().map(|p| turned(*p, u)).collect();
        bounds(&all)
    };
    let (lo, hi) = span(u);
    if (hi[0] - lo[0] > hi[1] - lo[1]) != rules.turned {
        u = [-u[1], u[0]];
    }
    let (lo, hi) = span(u);
    let region = {
        let ring = |r: &Vec<P>| r.iter().map(|p| turned(*p, u)).collect::<Vec<P>>();
        let loops = rings.iter().map(ring).collect();
        crate::floor::Boundary::polygons(loops).region().ok()?
    };
    let lines: Vec<[P; 2]> = carriers(snapshot, clean.z.0)
        .into_iter()
        .map(|l| l.map(|p| turned(p, u)))
        .collect();
    let back = |p: P| [p[0] * u[0] - p[1] * u[1], p[0] * u[1] + p[1] * u[0]];
    let mut across = Vec::new();
    while lo[1] + rules.width * count(across.len() + 1) < hi[1] - 0.05 && across.len() < MOST {
        across.push(lo[1] + rules.width * count(across.len() + 1));
    }
    let mut out = Vec::new();
    for strip in parts([lo[1], hi[1]], &across, rules.joint) {
        for (corner, whole) in cut_out(&region, &rectangle([lo[0], hi[0]], strip), object.id) {
            let ends = [corner[0], corner[0] + whole.size[0]];
            let mid = f64::midpoint(strip[0], strip[1]);
            // Where a line that carries the floor crosses the strip.
            let over: Vec<f64> = lines
                .iter()
                .filter(|[p, q]| {
                    (p[1] - mid) * (q[1] - mid) <= 0.0 && (q[1] - p[1]).abs() > (q[0] - p[0]).abs()
                })
                .map(|[p, q]| p[0] + (q[0] - p[0]) * (mid - p[1]) / (q[1] - p[1]))
                .collect();
            let wide = [corner[1], corner[1] + whole.size[1]];
            for cell in parts(ends, &cuts(ends, rules.length, &[], &over), rules.joint) {
                for (corner, panel) in cut_out(&region, &rectangle(cell, wide), object.id) {
                    let mut panel = panel.finished(object, &cast, false);
                    panel.span = way([corner[0], corner[0] + panel.size[0]], &over);
                    let place = |p: &P| back([p[0] + corner[0], p[1] + corner[1]]);
                    panel.plan = panel.outline.iter().map(place).collect();
                    out.push(panel);
                    if out.len() >= MOST {
                        return Some(out);
                    }
                }
            }
        }
    }
    Some(out)
}

#[allow(clippy::cast_precision_loss, reason = "a count of strips")]
fn count(n: usize) -> f64 {
    n as f64
}

/// The joints between the panels of the walls of `storey`, on both faces of each.
pub(crate) fn wall_joints(
    snapshot: &Snapshot,
    storey: ObjectId,
) -> Vec<(ObjectId, Vec<crate::tiling::WallJoint>)> {
    let mut out = Vec::new();
    for object in spatial::children(snapshot, WALL, storey) {
        let panels = panels(snapshot, &object);
        if panels.len() < 2 {
            continue;
        }
        let (Some(wall), Some(level)) = (
            Wall::of(snapshot, &object),
            structural::level_of(snapshot, &object),
        ) else {
            continue;
        };
        let base = level + wall.base_offset;
        let t = wall.tangent_at(0.0);
        let (low, high) = wall.extent();
        let foot = wall.point_at(0.0);
        let along = |p: P| (p[0] - foot[0]) * t[0] + (p[1] - foot[1]) * t[1];
        let mut lines = Vec::new();
        for (k, panel) in panels.iter().enumerate() {
            let Some(start) = panel.plan.first().copied().map(along) else {
                continue;
            };
            let edges = [(0.0, k > 0), (panel.size[0], k + 1 < panels.len())];
            for (x, _) in edges.into_iter().filter(|(_, inner)| *inner) {
                let top = top_at(&panel.outline, x);
                for (side, out) in [(low, [t[1], -t[0]]), (high, [-t[1], t[0]])] {
                    let s = start + x;
                    let (px, py) = (
                        foot[0] + t[0] * s - t[1] * side,
                        foot[1] + t[1] * s + t[0] * side,
                    );
                    lines.push(([[px, py, base], [px, py, base + top]], out));
                }
            }
        }
        out.push((object.id, lines));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joints_keep_clear_of_openings_and_lie_over_what_carries() {
        // Three parts of 4 m; the joint at 4 m would run through an opening from 3.5 to 4.6 m.
        assert_eq!(cuts([0.0, 12.0], 5.0, &[], &[]), vec![4.0, 8.0]);
        assert_eq!(cuts([0.0, 12.0], 5.0, &[[3.5, 4.6]], &[]), vec![3.5, 7.75]);
        assert_eq!(cuts([0.0, 12.0], 8.0, &[], &[3.0, 7.0]), vec![7.0]);
        assert!(cuts([0.0, 5.0], 5.0, &[], &[]).is_empty());
        // Over three walls, with a free end of 1.5 m that counts twice.
        let wide = |over: &[f64]| (way([0.0, 9.0], over) * 1000.0).round();
        assert_eq!(wide(&[-0.1, 4.0, 9.1]), 5100.0);
        assert_eq!(wide(&[0.0, 2.5, 5.0, 7.5]), 3000.0);
        assert_eq!(wide(&[]), 9000.0);
        assert_eq!(parts([0.0, 8.0], &[4.0], 0.02), [[0.0, 3.99], [4.01, 8.0]]);
    }
}
