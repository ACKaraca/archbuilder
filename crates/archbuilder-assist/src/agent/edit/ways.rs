//! How wide the ways through a room are, from each of its doors, openings and stairs to the others.

use arc_base::ObjectId;
use archbuilder_model::{spatial, types};

use super::layout::{Layout, P, Region, axis, bounds, dot, inside, length, local, plus, sub};
use super::slide::Obstacle;
use super::{round, uses};
use crate::agent::tools::Toolbox;
use crate::plan::Use;

/// What a person needs to pass, in meters.
pub(super) const WAY: f64 = 0.9;
/// The grid in which ways are looked for.
const STEP: f64 = 0.1;
/// How far into the room a door begins to be passed.
const FRONT: f64 = 0.35;
/// A hall with this much is as wide as one wishes; less of it is told.
const WIDE: f64 = 1.5;
/// The most points of one room.
const POINTS: usize = 40_000;

/// Where the ways of a room begin and end: its doors and openings, and its stairs.
fn gates(layout: &Layout, at: usize, obstacles: &[Obstacle]) -> Vec<P> {
    let region = &layout.regions[at];
    let mut out = Vec::new();
    for h in &layout.hosted {
        if h.kind == "window" || h.item.sill > 0.3 || h.item.width < 0.5 {
            continue;
        }
        out.extend(region.edges.iter().find_map(|e| {
            let t = dot(sub(h.at, e.a), e.direction());
            (e.wall == h.wall && t > 0.0 && t < e.length())
                .then(|| plus(plus(e.a, e.direction(), t), e.outward(), -FRONT))
        }));
    }
    for floor in obstacles.iter().filter(|o| !o.solid) {
        let (low, high) = bounds(&floor.points);
        let middle = [
            f64::midpoint(low[0], high[0]),
            f64::midpoint(low[1], high[1]),
        ];
        if inside(&region.polygon, middle) {
            out.push(middle);
        }
    }
    out
}

/// The sides of a shape.
fn sides(shape: &[P]) -> impl Iterator<Item = (P, P)> + '_ {
    shape
        .iter()
        .copied()
        .zip(shape.iter().copied().cycle().skip(1))
}

/// The free width at a point between `lines`: the least one across it, in four directions.
fn width(lines: &[(P, P)], p: P) -> f64 {
    let d = std::f64::consts::FRAC_1_SQRT_2;
    [[1.0, 0.0], [0.0, 1.0], [d, d], [d, -d]]
        .into_iter()
        .map(|d| {
            let (mut before, mut behind) = (f64::INFINITY, f64::INFINITY);
            for (a, b) in lines {
                let (s, r) = (sub(*b, *a), sub(*a, p));
                let across = d[0] * s[1] - d[1] * s[0];
                if across.abs() < 1e-9 {
                    continue;
                }
                let t = (r[0] * s[1] - r[1] * s[0]) / across;
                let k = (r[0] * d[1] - r[1] * d[0]) / across;
                if !(-1e-6..=1.0 + 1e-6).contains(&k) {
                    continue;
                }
                if t >= 0.0 {
                    before = before.min(t);
                } else {
                    behind = behind.min(-t);
                }
            }
            before + behind
        })
        .fold(f64::INFINITY, f64::min)
}

/// The first of the points that `k` is joined to; none when it is not free.
fn root(parent: &mut [Option<usize>], mut k: usize) -> Option<usize> {
    let mut up = parent[k]?;
    while up != k {
        parent[k] = parent[up];
        k = up;
        up = parent[k]?;
    }
    Some(k)
}

/// The clear width of the narrowest place that one has to pass between the doors, openings and
/// stairs of a room, `furniture` in it: 0 when there is no way. None when it has fewer than two.
pub(super) fn narrowest(
    layout: &Layout,
    at: usize,
    obstacles: &[Obstacle],
    furniture: &[Vec<P>],
) -> Option<f64> {
    let region = &layout.regions[at];
    let gates = gates(layout, at, obstacles);
    if gates.len() < 2 {
        return None;
    }
    let u = axis(&region.polygon);
    let own = |shape: &[P]| -> Vec<P> { shape.iter().map(|p| local(*p, u)).collect() };
    let polygon = own(&region.polygon);
    let (low, high) = bounds(&polygon);
    let solid: Vec<Vec<P>> = obstacles
        .iter()
        .filter(|o| o.solid)
        .map(|o| own(&o.points))
        .chain(furniture.iter().map(|f| own(f)))
        .filter(|shape| {
            let (l, h) = bounds(shape);
            (0..2).all(|i| l[i] < high[i] && h[i] > low[i])
        })
        .collect();
    // A room is open where only a line parts it from the next one.
    let walls = region
        .edges
        .iter()
        .filter(|e| layout.walls.contains_key(&e.wall))
        .map(|e| (local(e.a, u), local(e.b, u)));
    let lines: Vec<(P, P)> = walls
        .chain(solid.iter().flat_map(|shape| sides(shape)))
        .collect();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a room is below a kilometer"
    )]
    let [nx, ny] = [0, 1].map(|i| ((high[i] - low[i]) / STEP) as usize + 1);
    if nx * ny > POINTS {
        return None;
    }
    #[allow(clippy::cast_precision_loss, reason = "a small grid")]
    let point = |k: usize| {
        let half = STEP / 2.0;
        [
            low[0] + half + (k % nx) as f64 * STEP,
            low[1] + half + (k / nx) as f64 * STEP,
        ]
    };
    let mut free: Vec<(f64, usize)> = (0..nx * ny)
        .filter(|k| {
            let p = point(*k);
            inside(&polygon, p) && !solid.iter().any(|s| inside(s, p))
        })
        .map(|k| (width(&lines, point(k)), k))
        .collect();
    free.sort_by(|a, b| b.0.total_cmp(&a.0));
    // A gate counts from the widest point in front of it.
    let gates: Option<Vec<usize>> = gates
        .iter()
        .map(|gate| {
            let gate = local(*gate, u);
            let near = |(_, k): &&(f64, usize)| length(sub(point(*k), gate)) < 0.25;
            free.iter().find(near).map(|(_, k)| *k)
        })
        .collect();
    let Some(gates) = gates else {
        return Some(0.0);
    };
    // The widest points come first, until they join all gates.
    let mut parent: Vec<Option<usize>> = vec![None; nx * ny];
    for (width, k) in free {
        parent[k] = Some(k);
        let (i, j) = (k % nx, k / nx);
        let beside = [
            (i > 0).then(|| k - 1),
            (i + 1 < nx).then_some(k + 1),
            (j > 0).then(|| k.wrapping_sub(nx)),
            (j + 1 < ny).then_some(k + nx),
        ];
        for other in beside.into_iter().flatten() {
            if let (Some(a), Some(b)) = (root(&mut parent, k), root(&mut parent, other)) {
                parent[a] = Some(b);
            }
        }
        let first = root(&mut parent, gates[0]);
        if first.is_some() && gates.iter().all(|g| root(&mut parent, *g) == first) {
            return Some(width);
        }
    }
    Some(0.0)
}

/// How wide a way is that is too narrow `now`, and was not as narrow `before`.
pub(super) fn too_narrow(before: Option<f64>, now: Option<f64>) -> Option<f64> {
    now.zip(before)
        .filter(|(now, before)| *now < WAY - 0.01 && *now < before - 0.05)
        .map(|(now, _)| now)
}

/// Whether a room kept its walls.
fn same(a: &Region, b: &Region) -> bool {
    let [(al, ah), (bl, bh)] = [bounds(&a.polygon), bounds(&b.polygon)];
    (a.area - b.area).abs() < 0.01 && length(sub(al, bl)) < 0.01 && length(sub(ah, bh)) < 0.01
}

impl Toolbox<'_> {
    /// Refuses when a room that was in `old` has a way narrower than a person needs now. Tells
    /// which halls got narrower, and stay wide enough.
    pub(super) fn ways_kept(&self, old: &Layout) -> Result<Vec<String>, String> {
        let now = self.layout(old.storey);
        let mut told = Vec::new();
        let mut obstacles = None;
        for (at, region) in now.regions.iter().enumerate() {
            let Some(room) = &region.room else { continue };
            let Ok(was) = old.of_room(room.id) else {
                continue;
            };
            if same(&old.regions[was], region) {
                continue;
            }
            let obstacles = obstacles.get_or_insert_with(|| self.obstacles(old.storey));
            let before = narrowest(old, was, obstacles, &[]);
            let after = narrowest(&now, at, obstacles, &[]);
            if let Some(left) = too_narrow(before, after) {
                if left < 0.05 {
                    return Err(format!("{} would have no way through", room.label));
                }
                return Err(format!(
                    "{} would be only {} m wide where people pass; {WAY} m are needed",
                    room.label,
                    round(left)
                ));
            }
            let hall = matches!(
                uses::of_name(&room.name),
                Some(Use::Hall | Use::Corridor | Use::Lobby)
            );
            if let (true, Some(b), Some(a)) = (hall, before, after)
                && a < b - 0.05
                && a < WIDE
            {
                told.push(format!("{} is only {} m wide now", room.label, round(a)));
            }
        }
        Ok(told)
    }

    /// [`Self::ways_kept`] on every storey that `before` had.
    pub(super) fn all_ways_kept(&self, before: &arc_doc::Snapshot) -> Result<Vec<String>, String> {
        let now = self.workspace.snapshot();
        let mut told = Vec::new();
        for storey in spatial::objects(before, types::STOREY) {
            let id: ObjectId = storey.id;
            if spatial::get(&now, id).is_some() {
                told.extend(self.ways_kept(&Layout::read(before, id))?);
            }
        }
        Ok(told)
    }
}
