//! Giving a room more or less area: which of its sides, or which stretches of them, move how far.
//! A side that something stands behind moves beside it, as a recess, and one side can do what
//! another has no place for.

use arc_base::ObjectId;
use archbuilder_model::room;

use super::layout::{
    Hosted, Layout, P, Side, axis, bounds, dot, extents, inside, length, local, plus, sub, world,
};
use super::slide::{Obstacle, Run, runs};
use super::{label, round, uses};
use crate::Rules;
use crate::agent::tools::Toolbox;
use crate::plan::Use;

/// The least width of a recess.
const LEAST: f64 = 1.0;
/// A stretch does not end nearer than this to the end of its side.
const REST: f64 = 0.3;
/// The space around an opening beside a wall.
const BESIDE: f64 = 0.1;
/// What a room keeps in any case.
const KEEP: f64 = 0.6;
/// The free floor in front of a door that no wall may take.
const DOOR: f64 = 0.95;
/// Half the width a person walks through.
const BODY: f64 = 0.4;
/// The grid in which the ways of a room are looked for.
const STEP: f64 = 0.1;
/// The most a facade is offered to move for one room.
const FAR: f64 = 2.0;
/// Less than this is not worth an offer.
const OFFER: f64 = 0.2;
/// The area an answer may be off.
const EXACT: f64 = 0.05;
/// How many moves one request may take.
const MOVES: usize = 4;
/// How many stretches are tried for one move.
const TRIES: usize = 6;

/// How much an edit may ask of the rooms around.
#[derive(Clone, Copy)]
struct Demand {
    /// Only whole sides move, so that the rooms keep their simple shapes.
    straight: bool,
    /// The neighbors keep the least sizes of the rule set.
    kind: bool,
    /// Doors stay in their walls.
    doors: bool,
}

impl Demand {
    /// The demands from the kindest: a recess comes only after every straight way, and a neighbor
    /// smaller than usual only after both.
    fn all() -> impl Iterator<Item = Self> {
        (0..8).map(|k| Self {
            kind: k & 4 == 0,
            straight: k & 2 == 0,
            doors: k & 1 == 0,
        })
    }
}

/// A stretch of a side that can move.
struct Stretch {
    run: Run,
    /// How far, at most.
    reach: f64,
    /// The area a move of a meter gives.
    gain: f64,
    price: f64,
}

/// What limits a side, for a refusal.
#[derive(Default)]
struct Limits(Vec<(Side, f64, String)>);

impl Limits {
    fn note(&mut self, side: Side, gain: f64, why: &str) {
        match self.0.iter_mut().find(|(s, ..)| *s == side) {
            Some(old) if old.1 >= gain => {}
            Some(old) => *old = (side, gain, why.to_owned()),
            None => self.0.push((side, gain, why.to_owned())),
        }
    }
}

impl Toolbox<'_> {
    /// Gives the room `more` square meters, or takes them when negative. Says which walls moved
    /// and what followed.
    pub(super) fn give_area(
        &mut self,
        storey: ObjectId,
        id: ObjectId,
        more: f64,
        side: Option<Side>,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let start = self.layout(storey);
        let region = &start.regions[start.of_room(id)?];
        let mut limits = Limits::default();
        // What was reached with neighbors that keep their least sizes, and without.
        let mut most = [0.0_f64; 2];
        let calls = self.workspace.calls.len();
        for demand in Demand::all() {
            match self.give_at(storey, id, region.area + more, side, demand, &mut limits) {
                Ok(done) => return Ok(done),
                Err(got) => {
                    let most = &mut most[usize::from(!demand.kind)];
                    *most = most.max(got);
                }
            }
            self.back_to(calls)?;
        }
        // The first moves of a way that led nowhere say little; a smaller wish may fit.
        for kind in [true, false] {
            let most = &mut most[usize::from(!kind)];
            for part in [0.66, 0.33] {
                if *most > part * more.abs() {
                    break;
                }
                let demand = Demand {
                    straight: false,
                    kind,
                    doors: true,
                };
                let target = region.area + more * part;
                let fits = self
                    .give_at(storey, id, target, side, demand, &mut limits)
                    .is_ok();
                self.back_to(calls)?;
                if fits {
                    *most = part * more.abs();
                }
            }
            if *most > OFFER {
                break;
            }
        }
        let mut reasons: Vec<String> = Vec::new();
        for run in runs(region) {
            let there = run.side();
            if side.is_some_and(|s| s != there) {
                continue;
            }
            let facade = facade(&start, start.of_room(id)?, &run);
            let far = more / run.length();
            let reason = if facade && (0.0..=FAR).contains(&far) {
                format!(
                    "{}: a facade; only if the person wants a larger building, `extend_building` \
                     with side {} and distance {} would give it",
                    there.name(),
                    there.name(),
                    round(far)
                )
            } else if facade {
                format!("{}: a facade", there.name())
            } else if let Some((.., why)) = limits.0.iter().find(|(s, ..)| *s == there) {
                format!("{}: {why}", there.name())
            } else {
                continue;
            };
            if !reasons.contains(&reason) {
                reasons.push(reason);
            }
        }
        let best = if most[0] > OFFER {
            format!(
                " What fits is {} m²: ask for that, or first move what is in the way.",
                round(most[0] * more.signum())
            )
        } else if most[1] > OFFER {
            format!(
                " What fits is {} m², with a room beside it smaller than usual: ask for that, or \
                 first move what is in the way.",
                round(most[1] * more.signum())
            )
        } else {
            String::new()
        };
        Err(format!(
            "{} cannot {} {} m². {}.{best}",
            region.label(),
            if more > 0.0 { "get" } else { "give" },
            round(more.abs()),
            reasons.join("; ")
        ))
    }

    /// One way to the area; the error is how much of it was reached.
    #[allow(
        clippy::too_many_arguments,
        reason = "the request, the demand and what limits it"
    )]
    fn give_at(
        &mut self,
        storey: ObjectId,
        id: ObjectId,
        target: f64,
        side: Option<Side>,
        demand: Demand,
        limits: &mut Limits,
    ) -> Result<(Vec<String>, Vec<String>), f64> {
        let start = self.layout(storey);
        let mut done: Vec<(String, f64)> = Vec::new();
        let mut notes = Vec::new();
        let mut first = None;
        for _ in 0..MOVES {
            let layout = self.layout(storey);
            let at = layout.of_room(id).map_err(|_| 0.0)?;
            let area = layout.regions[at].area;
            let from = *first.get_or_insert(area);
            let left = target - area;
            if left.abs() <= EXACT {
                return Ok(in_all(&start, &layout, &done, notes));
            }
            let got = (area - from).abs();
            let mut found = self.stretches(&layout, at, side, left, demand, limits);
            let whole = |s: &Stretch| s.reach * s.gain >= left.abs() - 1e-6;
            found.sort_by(|a, b| {
                whole(b).cmp(&whole(a)).then(if whole(a) {
                    a.price.total_cmp(&b.price)
                } else {
                    (b.reach * b.gain).total_cmp(&(a.reach * a.gain))
                })
            });
            let mut moved = false;
            let whole = found.iter().take(TRIES).map(|s| (s, 1.0));
            let shorter = found.iter().take(TRIES / 2).map(|s| (s, 0.6));
            for (s, part) in whole.chain(shorter) {
                let by = left.signum() * (left.abs() / s.gain).min(s.reach) * part;
                match self.attempt(|t| t.slide_exactly(&layout, at, id, s, by, left * part)) {
                    Ok((by, more)) => {
                        let wall = wall_of(&layout, at, &s.run);
                        match done.iter_mut().find(|(w, _)| *w == wall) {
                            Some((_, far)) => *far += by,
                            None => done.push((wall, by)),
                        }
                        notes.extend(more);
                        moved = true;
                        break;
                    }
                    Err(why) => limits.note(s.run.side(), s.reach * s.gain, &why),
                }
            }
            if !moved {
                return Err(got);
            }
        }
        let now = self.layout(storey);
        let area = now.of_room(id).map(|at| now.regions[at].area);
        match (area, first) {
            (Ok(area), _) if (target - area).abs() <= EXACT => {
                Ok(in_all(&start, &now, &done, notes))
            }
            (Ok(area), Some(from)) => Err((area - from).abs()),
            _ => Err(0.0),
        }
    }

    /// Moves a stretch by `by`, once more when it gave another area than it should. Gives how far
    /// it moved.
    fn slide_exactly(
        &mut self,
        layout: &Layout,
        at: usize,
        id: ObjectId,
        stretch: &Stretch,
        by: f64,
        left: f64,
    ) -> Result<(f64, Vec<String>), String> {
        let before = layout.regions[at].area;
        let calls = self.workspace.calls.len();
        let notes = self.slide(layout, at, &stretch.run, by)?;
        let now = self.layout(layout.storey);
        self.still_open(layout, &now)?;
        let got = now.regions[now.of_room(id)?].area - before;
        let partial = by.abs() * stretch.gain + EXACT < left.abs();
        if (got - left).abs() <= EXACT || (partial && got.abs() < left.abs()) {
            return Ok((by, notes));
        }
        if got * left <= 0.0 {
            return Err("the walls around do not let it become that size".to_owned());
        }
        self.back_to(calls)?;
        let by = by * left / got;
        let notes = self.slide(layout, at, &stretch.run, by)?;
        self.still_open(layout, &self.layout(layout.storey))?;
        Ok((by, notes))
    }

    /// Refuses when a room was cut in two, or when a person cannot walk any more from door to door
    /// in a room that changed.
    fn still_open(&self, old: &Layout, now: &Layout) -> Result<(), String> {
        if now.regions.len() != old.regions.len() {
            return Err("it would cut a room in two".to_owned());
        }
        let snapshot = self.workspace.snapshot();
        for entry in room::of_storey(&snapshot, old.storey) {
            if entry.area().is_none() && old.of_room(entry.id).is_ok() {
                return Err(format!(
                    "the walls of {} would not close",
                    label(&entry.room)
                ));
            }
        }
        let obstacles = self.obstacles(old.storey);
        for (at, region) in now.regions.iter().enumerate() {
            let Some(room) = &region.room else { continue };
            let Ok(was) = old.of_room(room.id) else {
                continue;
            };
            if (old.regions[was].area - region.area).abs() > 0.01
                && parts(now, at, &obstacles) > parts(old, was, &obstacles)
            {
                return Err(format!("{} would have no way through", room.label));
            }
        }
        Ok(())
    }

    /// The stretches of the sides that can move by some distance toward `left`.
    fn stretches(
        &self,
        layout: &Layout,
        at: usize,
        side: Option<Side>,
        left: f64,
        demand: Demand,
        limits: &mut Limits,
    ) -> Vec<Stretch> {
        let rules = Rules::named(if self.turkish() { "tr" } else { "default" }).ok();
        let obstacles = self.obstacles(layout.storey);
        let field = Field {
            layout,
            at,
            out: left > 0.0,
            demand,
            rules: rules.as_ref(),
            obstacles: &obstacles,
            across_dwellings: self.across_dwellings,
            kept: &self.keep,
        };
        let mut out = Vec::new();
        for run in runs(&layout.regions[at]) {
            if side.is_some_and(|s| s != run.side()) {
                continue;
            }
            let long = run.long();
            let ends = field.ends(&run);
            for (k, from) in ends.iter().enumerate() {
                for to in &ends[k + 1..] {
                    if to - from < LEAST.min(long - 1e-6) {
                        continue;
                    }
                    if demand.straight && to - from < long - 1e-6 {
                        continue;
                    }
                    let part = run.part((*from, *to));
                    if part.edges.is_empty() {
                        continue;
                    }
                    let (reach, why) = field.reach(&part);
                    let half = field.half(&part);
                    let cuts = [part.before, part.after]
                        .iter()
                        .filter(|e| e.is_none())
                        .count();
                    #[allow(clippy::cast_precision_loss, reason = "0, 1 or 2")]
                    let cuts = cuts as f64;
                    // The return walls of a recess stand in the room that grows.
                    let gain = part.length() + cuts * half * if field.out { -1.0 } else { 1.0 };
                    limits.note(run.side(), reach * gain, &why);
                    if reach < 0.02 || gain < 0.3 || reach * gain < 0.25_f64.min(left.abs()) {
                        continue;
                    }
                    let by = left.signum() * (left.abs() / gain).min(reach);
                    // A deep narrow recess is worth less than a shallow long one.
                    let price =
                        self.price(layout, at, &part, by) + cuts * (1.0 + by.abs() / part.length());
                    out.push(Stretch {
                        run: part,
                        reach,
                        gain,
                        price,
                    });
                }
            }
        }
        out
    }
}

/// How many parts of a room no person can walk between: the doors and the widest place count.
pub(super) fn parts(layout: &Layout, at: usize, obstacles: &[Obstacle]) -> usize {
    let region = &layout.regions[at];
    // Along the room's own sides, so that a turned room reads as a straight one.
    let u = axis(&region.polygon);
    let (low, high) = bounds(
        &region
            .polygon
            .iter()
            .map(|p| local(*p, u))
            .collect::<Vec<_>>(),
    );
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a room is below a kilometer"
    )]
    let [nx, ny] = [0, 1].map(|i| ((high[i] - low[i]) / STEP) as usize + 1);
    #[allow(clippy::cast_precision_loss, reason = "a small grid")]
    let point = |i: usize, j: usize| world([low[0] + i as f64 * STEP, low[1] + j as f64 * STEP], u);
    let clear = |p: P| {
        inside(&region.polygon, p)
            && region.edges.iter().all(|e| {
                let t = dot(sub(p, e.a), e.direction()).clamp(0.0, e.length());
                length(sub(p, plus(e.a, e.direction(), t))) > BODY
            })
            && !obstacles.iter().any(|o| o.solid && inside(&o.points, p))
    };
    let mut part = vec![0_usize; nx * ny];
    let mut count = 0;
    for start in 0..nx * ny {
        if part[start] != 0 || !clear(point(start % nx, start / nx)) {
            continue;
        }
        count += 1;
        part[start] = count;
        let mut open = vec![start];
        while let Some(k) = open.pop() {
            let (i, j) = (k % nx, k / nx);
            for (x, y) in [
                (i.wrapping_sub(1), j),
                (i + 1, j),
                (i, j.wrapping_sub(1)),
                (i, j + 1),
            ] {
                if x < nx && y < ny && part[y * nx + x] == 0 && clear(point(x, y)) {
                    part[y * nx + x] = count;
                    open.push(y * nx + x);
                }
            }
        }
    }
    // The part in front of each door; a door without one is a part of its own.
    let near = |p: P| {
        (0..nx * ny)
            .filter(|k| part[*k] != 0)
            .map(|k| (length(sub(point(k % nx, k / nx), p)), part[k]))
            .filter(|(far, _)| *far < 0.9)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, part)| part)
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut closed = 0;
    for h in layout.hosted.iter().filter(|h| h.kind != "window") {
        if region.edges.iter().any(|e| {
            let t = dot(sub(h.at, e.a), e.direction());
            e.wall == h.wall && t > 0.0 && t < e.length()
        }) {
            match near(h.at) {
                Some(part) => _ = seen.insert(part),
                None => closed += 1,
            }
        }
    }
    let widest = archbuilder_model::room::pole_of(std::slice::from_ref(&region.polygon));
    if let Some(part) = widest.and_then(near) {
        seen.insert(part);
    }
    seen.len() + closed
}

/// Whether the outside is behind the side.
fn facade(layout: &Layout, at: usize, run: &Run) -> bool {
    run.edges
        .iter()
        .any(|e| layout.across(at, e).iter().any(|a| a.region.is_none()))
}

/// The words for a stretch of a side.
fn wall_of(layout: &Layout, at: usize, run: &Run) -> String {
    let part = if run.before.is_none() || run.after.is_none() {
        format!("{} m of ", round(run.length()))
    } else {
        String::new()
    };
    let label = layout.regions[at].label();
    format!("{part}the {} wall of {label}", run.side().name())
}

/// What several moves came to: each wall and each opening is told once, with its whole way.
fn in_all(
    start: &Layout,
    now: &Layout,
    done: &[(String, f64)],
    notes: Vec<String>,
) -> (Vec<String>, Vec<String>) {
    let done = done
        .iter()
        .map(|(wall, by)| {
            let way = if *by > 0.0 { "outward" } else { "inward" };
            format!("{wall} moved {} m {way}", round(by.abs()))
        })
        .collect();
    let place = |layout: &Layout, name: &str| {
        let found = layout.hosted.iter().find(|h| h.name == name);
        found.map(|h| h.at)
    };
    // The last note about an opening holds; an earlier one was only on the way there.
    let mut last: Vec<(String, String)> = Vec::new();
    for note in notes {
        let (key, note) = match (note.split_once(" moved "), note.split_once(" is only ")) {
            (Some((name, _)), _) => match (place(start, name), place(now, name)) {
                (Some(from), Some(to)) => {
                    let far = round(length(sub(to, from)));
                    (format!("{name} moved"), format!("{name} moved {far} m"))
                }
                _ => (note.clone(), note),
            },
            (_, Some((name, _))) => (format!("{name} is only"), note),
            _ => (note.clone(), note),
        };
        match last.iter_mut().find(|(k, _)| *k == key) {
            Some((_, old)) => *old = note,
            None => last.push((key, note)),
        }
    }
    (done, last.into_iter().map(|(_, note)| note).collect())
}

/// What a side of a region can move into.
struct Field<'a> {
    layout: &'a Layout,
    at: usize,
    /// Whether the side moves outward.
    out: bool,
    demand: Demand,
    rules: Option<&'a Rules>,
    obstacles: &'a [Obstacle],
    /// Whether the walls between dwellings may move.
    across_dwellings: bool,
    /// The rooms that give nothing.
    kept: &'a [ObjectId],
}

impl Field<'_> {
    fn half(&self, run: &Run) -> f64 {
        run.edges
            .iter()
            .filter_map(|e| self.layout.wall(e.wall))
            .map(|w| w.thickness / 2.0)
            .fold(0.05, f64::max)
    }

    /// Whether the wall of `h` runs across the side.
    fn crosses(&self, h: &Hosted, u: P) -> bool {
        self.layout
            .wall(h.wall)
            .is_some_and(|w| dot(w.tangent_at(h.item.distance), u).abs() < 1e-3)
    }

    /// Where a stretch of the side can begin and end: its corners, the walls behind it, and beside
    /// what stands in the way.
    fn ends(&self, run: &Run) -> Vec<f64> {
        let Some(first) = run.edges.first() else {
            return Vec::new();
        };
        let (from, u, n) = (first.a, first.direction(), first.outward());
        let (long, half) = (run.long(), self.half(run));
        let mut out = vec![0.0, long];
        let mut add = |t: f64| {
            if t > REST && t < long - REST {
                out.push(t);
            }
        };
        for edge in &run.edges {
            let offset = dot(sub(edge.a, from), u);
            let across = self.layout.across(self.at, edge);
            for pair in across.windows(2) {
                add(offset + f64::midpoint(pair[0].span.1, pair[1].span.0));
            }
        }
        let ahead = |(near, far): (f64, f64)| if self.out { far > 0.0 } else { near < 0.0 };
        let mut beside = |points: &[P], gap: f64| {
            let [(l, r), depth] = extents(points, from, u, n);
            if r > 0.0 && l < long && ahead(depth) {
                add(l - gap);
                add(r + gap);
            }
        };
        for o in self.obstacles {
            beside(&o.points, half + 0.02);
        }
        for h in &self.layout.hosted {
            if run.edges.iter().any(|e| e.wall == h.wall) {
                let w = h.item.width / 2.0;
                beside(&[plus(h.at, u, -w), plus(h.at, u, w)], half + BESIDE);
                // The place counts for both ways the side can move.
                let t = dot(sub(h.at, from), u);
                for t in [t - w - half - BESIDE, t + w + half + BESIDE] {
                    beside(
                        &[plus(plus(from, u, t), n, if self.out { 1.0 } else { -1.0 })],
                        0.0,
                    );
                }
            } else if h.kind != "window"
                && let Some(floor) = self.layout.door_floor(h, DOOR)
            {
                beside(&floor, half + 0.02);
            }
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 0.03);
        out
    }

    /// How deep a room stays at least behind a side that moves into it, and the most a side may
    /// take of it.
    fn keeps(&self, j: usize) -> (f64, f64) {
        let region = &self.layout.regions[j];
        let use_ = region.room.as_ref().and_then(|r| uses::of_name(&r.name));
        let num = |key: &str| self.rules.map_or(KEEP, |r| r.num(key));
        let free = f64::INFINITY;
        match use_ {
            Some(Use::Corridor) => (num("corridor.min_width.residential"), free),
            Some(Use::Hall | Use::Lobby) => (num("hall.min_width"), free),
            // They stand above each other through the storeys.
            Some(Use::Elevator | Use::Services) => (f64::INFINITY, 0.0),
            // The person asked for less of the room itself.
            _ if j == self.at => (KEEP, free),
            Some(u) if self.demand.kind => match uses::rule_key(u) {
                Some(key) => (
                    num(&format!("room.{key}.min_width")),
                    (region.area - num(&format!("room.{key}.min_area"))).max(0.0),
                ),
                None => (1.5, region.area / 2.0),
            },
            _ => (KEEP, region.area / 2.0),
        }
    }

    /// How far a stretch can move, and what ends it.
    fn reach(&self, run: &Run) -> (f64, String) {
        let Some(first) = run.edges.first() else {
            return (0.0, String::new());
        };
        let layout = self.layout;
        let (from, u, n) = (first.a, first.direction(), first.outward());
        let ahead = if self.out { n } else { [-n[0], -n[1]] };
        let (long, half) = (run.long(), self.half(run));
        let mut best = Best(f64::INFINITY, String::new());
        for edge in &run.edges {
            let Some(wall) = layout.wall(edge.wall).filter(|w| !w.is_arc()) else {
                return (0.0, "there is no straight wall".to_owned());
            };
            if let Some(why) = layout.border(self.at, edge)
                && !self.across_dwellings
            {
                return (0.0, why);
            }
            let across = layout.across(self.at, edge);
            for a in &across {
                let Some(next) = a.region else {
                    return (0.0, "a facade".to_owned());
                };
                let j = if self.out { next } else { self.at };
                let region = &layout.regions[j];
                if region
                    .room
                    .as_ref()
                    .is_some_and(|r| self.kept.contains(&r.id))
                {
                    return (0.0, format!("{} keeps its size", region.label()));
                }
                let (keep, most) = self.keeps(j);
                let base = if self.out { wall.thickness } else { 0.0 };
                let mut t = a.span.0 + 0.02;
                while t < a.span.1 {
                    let face = plus(plus(edge.a, edge.direction(), t), n, base);
                    let depth = region.depth(face, ahead);
                    best.limit(depth - keep, || {
                        format!(
                            "{} is {} m deep there and keeps {} m",
                            region.label(),
                            round(depth),
                            round(keep)
                        )
                    });
                    t += 0.15;
                }
                best.limit(most / (a.span.1 - a.span.0), || {
                    format!("{} has only {} m²", region.label(), round(region.area))
                });
            }
        }
        // What stands in the way, over the stretch and the walls that close a recess.
        let margin = [run.before, run.after].map(|e| if e.is_none() { half } else { -0.02 });
        let base = if self.out { 2.0 * half } else { 0.0 };
        let free = |points: &[P]| {
            let [(l, r), (near, far)] = extents(points, from, u, ahead);
            if l < long + margin[1] - 0.01 && r > 0.01 - margin[0] && far > base + 0.02 {
                near - base - 0.01
            } else {
                f64::INFINITY
            }
        };
        for o in self.obstacles {
            best.limit(free(&o.points), || format!("{} is in the way", o.name));
        }
        for h in &layout.hosted {
            if run.edges.iter().any(|e| e.wall == h.wall) {
                let t = dot(sub(h.at, from), u);
                let w = h.item.width / 2.0 + half + 0.05;
                if (run.before.is_none() && t.abs() < w)
                    || (run.after.is_none() && (t - long).abs() < w)
                {
                    return (0.0, format!("{} is where the wall would be cut", h.name));
                }
                continue;
            }
            let t = dot(sub(h.at, from), u);
            // Doors and windows in the walls that end at the side move along with it.
            if self.crosses(h, u) && (t.abs() < 0.6 || (t - long).abs() < 0.6) {
                if self.demand.doors
                    && let Some(free) = self.slack(h, ahead, base, from)
                {
                    best.limit(free, || format!("{} needs its place in its wall", h.name));
                }
                continue;
            }
            if h.kind != "window"
                && let Some(floor) = layout.door_floor(h, DOOR)
            {
                best.limit(free(&floor), || format!("{} opens there", h.name));
            }
        }
        (best.0, best.1)
    }

    /// How far a side can move along the wall of `h` until the doors and windows of the rooms
    /// there have no place any more.
    fn slack(&self, h: &Hosted, ahead: P, base: f64, from: P) -> Option<f64> {
        let layout = self.layout;
        let place = |p: P| dot(sub(p, from), ahead);
        if place(h.at) < base {
            return None;
        }
        layout.regions.iter().enumerate().find_map(|(j, region)| {
            let edge = region.edges.iter().find(|e| {
                let t = dot(sub(h.at, e.a), e.direction());
                e.wall == h.wall && t > 0.0 && t < e.length()
            })?;
            let t = dot(sub(h.at, edge.a), edge.direction());
            let span = layout
                .across(j, edge)
                .into_iter()
                .find(|a| t > a.span.0 && t < a.span.1)?
                .span;
            let ends = [span.0, span.1].map(|t| place(plus(edge.a, edge.direction(), t)));
            let far = ends[0].max(ends[1]);
            let need: f64 = layout
                .along(edge, span)
                .iter()
                .map(|o| o.item.width + BESIDE)
                .sum();
            Some(far - base - need - BESIDE)
        })
    }
}

/// The least distance so far, and what set it.
struct Best(f64, String);

impl Best {
    fn limit(&mut self, by: f64, why: impl Fn() -> String) {
        if by < self.0 {
            *self = Self(by.max(0.0), why());
        }
    }
}
