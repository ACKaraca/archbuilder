//! A preliminary load-bearing scheme: columns, beams and footings or a raft for a frame; strip
//! footings and ring beams for a small house that stands on its walls. Sizes are rules of thumb
//! from the `structure.*` values of the rule set; an engineer has to check them.

use arc_base::{ObjectId, Result};
use archbuilder_model::floor::Derived as FloorOutline;
use archbuilder_model::foundation::{Foundation, FoundationKind};
use archbuilder_model::structural::{self, Beam, Column};
use archbuilder_model::{phase, spatial, types};
use serde_json::{Value, json};

use super::read::{self, Block, Level, P, dist, inside};
use super::{Completion, Scene};
use crate::plan::{Finding, Severity, Use};
use crate::steps::{Step, reference};

/// Wall lines closer than this are one grid line.
const SAME_LINE: f64 = 0.35;
/// A column that stands is taken for the one this scheme would put within this distance.
const SAME_COLUMN: f64 = 1.5;
/// The width of a column that has to fit a narrow pier.
const SLIM: f64 = 0.3;
/// How far behind a facade without piers the columns stand.
const SET_BACK: f64 = 1.6;
/// Interior walls at least this thick carry floors in a wall-bearing house.
const BEARING: f64 = 0.15;

/// The commands of this part.
///
/// # Errors
/// The errors of reading the document.
#[allow(clippy::unnecessary_wraps, reason = "every part has the same form")]
pub fn complete(scene: &Scene<'_>) -> Result<Completion> {
    let mut out = Completion::default();
    let mut reports = Vec::new();
    for (index, block) in read::blocks(scene).iter().enumerate() {
        let mut job = Job {
            scene,
            block,
            index,
            out: &mut out,
            columns: 0,
            beams: 0,
            footings: 0,
            longest: 0.0,
        };
        let (scheme, sizes) = if job.bears_on_walls() {
            ("bearing_walls", job.walls())
        } else {
            ("frame", job.frame())
        };
        let mut report = json!({
            "scheme": scheme,
            "columns": job.columns,
            "beams": job.beams,
            "footings": job.footings,
            "longest_span_m": (job.longest * 100.0).round() / 100.0,
            "preliminary": true,
        });
        if let (Some(all), Value::Object(more)) = (report.as_object_mut(), sizes) {
            all.extend(more);
        }
        reports.push(report);
    }
    out.report = json!({ "buildings": reports });
    Ok(out)
}

struct Job<'a> {
    scene: &'a Scene<'a>,
    block: &'a Block,
    index: usize,
    out: &'a mut Completion,
    columns: usize,
    beams: usize,
    footings: usize,
    longest: f64,
}

/// A column a grid crossing asks for.
struct Want {
    at: P,
    /// The highest storey it reaches.
    top: usize,
    /// Whether a wall is under it on every storey.
    wall: bool,
    line: [Option<usize>; 2],
    slim: bool,
}

/// A column of the scheme.
struct Post {
    at: P,
    /// The grid lines it belongs to.
    line: [Option<usize>; 2],
    /// The highest storey it reaches.
    top: usize,
    /// The identifier, or the name its step binds, when it stands on the ground.
    refs: Value,
}

impl Job<'_> {
    fn num(&self, key: &str) -> f64 {
        self.scene.rules.num(&format!("structure.{key}"))
    }

    fn finding(&mut self, rule: &str, value: f64, limit: f64, storey: usize) {
        let rule = format!("structure.{rule}");
        let index = self.index;
        if let Some(f) = self
            .out
            .findings
            .iter_mut()
            .find(|f| f.rule == rule && f.building == index)
        {
            f.value = if limit > 0.0 {
                f.value.max(value)
            } else {
                f.value + value
            };
            return;
        }
        self.out.findings.push(Finding {
            rule,
            severity: Severity::Warning,
            value,
            limit,
            building: index,
            storey,
            cell: None,
            room: None,
            verified: false,
        });
    }

    fn push(&mut self, command: &str, params: Value) {
        self.out.steps.push(Step::new(command, params).optional());
    }

    /// Whether the building is low and small enough to stand on its walls: few storeys, short
    /// spans, no corridor and no columns already there.
    fn bears_on_walls(&self) -> bool {
        #[allow(clippy::cast_precision_loss, reason = "a storey count")]
        let storeys = self.block.levels.len() as f64;
        let has_columns = self
            .block
            .levels
            .iter()
            .any(|l| !spatial::children(self.scene.snapshot, types::COLUMN, l.id).is_empty());
        let span = self.num("bearing_span");
        !has_columns
            && storeys <= self.num("bearing_storeys")
            && self.block.levels.iter().all(|l| {
                l.rooms.iter().all(|r| {
                    let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
                    for p in &r.polygon {
                        low = [low[0].min(p[0]), low[1].min(p[1])];
                        high = [high[0].max(p[0]), high[1].max(p[1])];
                    }
                    r.use_ != Use::Corridor && (high[0] - low[0]).min(high[1] - low[1]) <= span
                })
            })
            && self.block.levels.first().is_some_and(|l| {
                let (low, high) = l.bounds();
                (high[0] - low[0]) * (high[1] - low[1]) <= 300.0
            })
    }

    /// Strip footings and ring beams on the bearing walls.
    fn walls(&mut self) -> Value {
        let snapshot = self.scene.snapshot;
        let bears = |w: &read::Seg| w.whole && (w.inward.is_some() || w.thickness >= BEARING);
        let Some(ground) = self.block.levels.first() else {
            return json!({});
        };
        let founded: Vec<ObjectId> = spatial::children(snapshot, types::FOUNDATION, ground.id)
            .iter()
            .filter_map(|o| Foundation::from_values(&o.values))
            .filter_map(|f| f.wall)
            .collect();
        let load = self.num("floor_load");
        #[allow(clippy::cast_precision_loss, reason = "a storey count")]
        let floors = (self.block.levels.len() + 1) as f64;
        let width = up(
            self.num("bearing_span") / 2.0 * load * floors / self.num("soil_bearing"),
            0.1,
        )
        .max(0.5);
        let strips: Vec<String> = ground
            .walls
            .iter()
            .filter(|w| bears(w) && !founded.contains(&w.id))
            .map(|w| w.id.to_string())
            .collect();
        if !strips.is_empty() {
            self.footings = strips.len();
            self.push(
                "archbuilder.footing.under_walls",
                json!({"storey": ground.id.to_string(), "hosts": strips, "width": width}),
            );
        }
        for level in &self.block.levels {
            let there = beams_of(self.scene, self.block, level);
            for w in level.walls.iter().filter(|w| bears(w) && w.length() > 0.5) {
                self.longest = self.longest.max(span_beside(level, w));
                if there.iter().any(|b| same(*b, [w.a, w.b])) {
                    continue;
                }
                let section = format!("{:.0}x30", (w.thickness.clamp(0.2, 0.4) * 100.0).round());
                self.beam(level, w.a, w.b, &section, false);
            }
        }
        json!({"strip_width_m": width, "ring_beams": "over the openings, on the bearing walls"})
    }

    fn beam(&mut self, level: &Level, a: P, b: P, section: &str, cut_back: bool) {
        let (a, b) = (self.block.frame.world(a), self.block.frame.world(b));
        self.beams += 1;
        self.push(
            "archbuilder.beam.create",
            json!({
                "storey": level.id.to_string(),
                "start": a,
                "end": b,
                "z": level.height,
                "section": section,
                "cut_back": cut_back,
            }),
        );
    }

    /// Columns where grid lines along the walls cross, beams between them and their foundations.
    fn frame(&mut self) -> Value {
        let mut lines = [self.grid(0), self.grid(1)];
        self.set_back(&mut lines);
        let (span_max, stress, load) = (
            self.num("span_max"),
            self.num("concrete_stress"),
            self.num("floor_load"),
        );
        // The widest bays say how much one column carries.
        let bay = |l: &[f64]| l.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
        let (bx, by) = (bay(&lines[0]).min(span_max), bay(&lines[1]).min(span_max));
        #[allow(clippy::cast_precision_loss, reason = "a storey count")]
        let storeys = self.block.levels.len() as f64;
        let side = up((bx * by * load * storeys / stress).sqrt(), 0.05).max(self.num("column_min"));
        let depth = up(bx.max(by) / 12.0, 0.05).clamp(0.4, 0.7);
        let column = format!("{0:.0}x{0:.0}", side * 100.0);
        let beam = format!("30x{:.0}", depth * 100.0);

        let posts = self.columns(&lines, side, &column);
        self.beams_between(&posts, &lines, side, &beam);
        let foundation = self.foundations(&posts, bx * by * load * (storeys + 1.0));
        json!({
            "column_section": column,
            "beam_section": beam,
            "foundation": foundation,
        })
    }

    /// The grid positions across axis `axis`: along the walls, at sensible spans.
    fn grid(&self, axis: usize) -> Vec<f64> {
        let (min, ideal, max) = (
            self.num("span_min"),
            self.num("span_ideal"),
            self.num("span_max"),
        );
        // Position and length of every wall that runs across the axis.
        let mut walls: Vec<(f64, f64)> = Vec::new();
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for level in &self.block.levels {
            for w in &level.walls {
                if w.dir()[axis].abs() < 0.05 {
                    walls.push(((w.a[axis] + w.b[axis]) / 2.0, w.length()));
                    low = low.min(w.a[axis]);
                    high = high.max(w.a[axis]);
                }
            }
        }
        if !low.is_finite() || high - low < 0.5 {
            let (a, b) = self
                .block
                .levels
                .first()
                .map_or(([0.0; 2], [0.0; 2]), Level::bounds);
            (low, high) = (a[axis], b[axis]);
        }
        walls.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut clusters: Vec<(f64, f64)> = Vec::new();
        for (at, length) in walls {
            match clusters.last_mut() {
                Some((c, l)) if at - *c < SAME_LINE => {
                    *c = (*c * *l + at * length) / (*l + length);
                    *l += length;
                }
                _ => clusters.push((at, length)),
            }
        }
        #[allow(clippy::cast_precision_loss, reason = "a storey count")]
        let storeys = self.block.levels.len() as f64;
        let blocked = |v| self.blocked(axis, v);
        // Candidates with what it costs to stand a line there.
        let mut at: Vec<(f64, f64)> = clusters
            .iter()
            .filter(|c| c.0 > low + 0.2 && c.0 < high - 0.2)
            .map(|c| (c.0, 6.0 * blocked(c.0) - (c.1 / storeys).min(12.0) / 4.0))
            .collect();
        let mut free = low + 0.5;
        while free < high - 0.2 && at.len() < 600 {
            if clusters.iter().all(|c| (c.0 - free).abs() > SAME_LINE) {
                at.push((free, 3.0 + 6.0 * blocked(free)));
            }
            free += 0.25;
        }
        // The ends are the middle lines of the outermost walls.
        let end = |v: f64| {
            clusters
                .iter()
                .map(|c| c.0)
                .find(|c| (c - v).abs() < SAME_LINE)
                .unwrap_or(v)
        };
        at.push((end(low), 0.0));
        at.push((end(high), 0.0));
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        cheapest(&at, [min, ideal, max])
    }

    /// The share of the crossing walls on which a column at `v` would stand in an opening; the
    /// facade counts more.
    fn blocked(&self, axis: usize, v: f64) -> f64 {
        let (mut hit, mut all) = (0.0, 0.0);
        for w in self.block.levels.iter().flat_map(|l| &l.walls) {
            if w.dir()[axis].abs() > 0.95 {
                let (along, across) = w.project(if axis == 0 { [v, w.a[1]] } else { [w.a[0], v] });
                if across < 0.05 && along > 0.0 && along < w.length() {
                    let weight = if w.inward.is_some() { 3.0 } else { 1.0 };
                    all += weight;
                    if w.holes
                        .iter()
                        .any(|h| along > h.from - 0.3 && along < h.to + 0.3)
                    {
                        hit += weight;
                    }
                }
            }
        }
        if all > 0.0 { hit / all } else { 0.0 }
    }

    /// Whether a column may stand at `p` on the storey; and whether a wall is there.
    fn fits(level: &Level, p: P, half: f64) -> Option<bool> {
        let mut on_wall = false;
        for w in &level.walls {
            let (along, across) = w.project(p);
            if across < w.thickness / 2.0 + half
                && along > -half - w.thickness
                && along < w.length() + half + w.thickness
            {
                if w.holes
                    .iter()
                    .any(|h| along > h.from - half - 0.02 && along < h.to + half + 0.02)
                {
                    return None;
                }
                on_wall |= across < 0.05 + w.thickness / 2.0;
            }
        }
        for (_, outline) in &level.voids {
            let near_wall = level.wall_gap(p) < 0.05;
            if inside(outline, p) && !near_wall {
                return None;
            }
        }
        if !on_wall {
            let service = level.rooms.iter().any(|r| {
                matches!(
                    r.use_,
                    Use::Corridor | Use::Stair | Use::Elevator | Use::Services
                ) && inside(&r.polygon, p)
            });
            // Not in the middle of a room when a wall is near, and never in a corridor.
            if service || level.wall_gap(p) < 1.2 {
                return None;
            }
        }
        Some(on_wall)
    }

    /// The column of a grid crossing: at the crossing, or moved along a grid line or onto a wall
    /// until it keeps out of the openings on every storey it passes.
    fn place(&self, at: P, half: f64) -> Option<(P, usize, bool)> {
        let levels = &self.block.levels;
        let mut tries = vec![(0.0, at)];
        // Fine steps: the common part of the piers of several storeys can be narrow.
        for step in 1..=60 {
            let d = f64::from(step) * 0.05;
            for q in [
                [at[0] + d, at[1]],
                [at[0] - d, at[1]],
                [at[0], at[1] + d],
                [at[0], at[1] - d],
            ] {
                tries.push((d, q));
            }
        }
        for level in levels {
            for w in &level.walls {
                let q = w.nearest(at);
                if dist(at, q) < 1.5 {
                    tries.push((dist(at, q), q));
                }
            }
        }
        let mut found: Option<(f64, P, usize, bool)> = None;
        for (moved, q) in tries {
            let count = levels
                .iter()
                .take_while(|l| {
                    // In a room or in a wall, never beside the facade.
                    l.covers(q)
                        && (l.wall_gap(q) < 0.02
                            || l.rooms.is_empty()
                            || l.rooms.iter().any(|r| inside(&r.polygon, q)))
                })
                .count();
            if count == 0 {
                continue;
            }
            let walls: Option<Vec<bool>> = levels
                .iter()
                .take(count)
                .map(|l| Self::fits(l, q, half))
                .collect();
            let Some(walls) = walls else { continue };
            let off = walls.iter().filter(|w| !**w).count();
            #[allow(clippy::cast_precision_loss, reason = "a storey count")]
            let score = moved + off as f64 / count as f64;
            if found.is_none_or(|f| score < f.0) {
                found = Some((score, q, count - 1, off == 0));
            }
        }
        found.map(|(_, q, top, wall)| (q, top, wall))
    }

    /// The columns that stand, by storey.
    fn standing(&self) -> Vec<Vec<(ObjectId, P)>> {
        let snapshot = self.scene.snapshot;
        self.block
            .levels
            .iter()
            .map(|l| {
                spatial::children(snapshot, types::COLUMN, l.id)
                    .iter()
                    .filter(|o| !phase::is_demolished(snapshot, o.id))
                    .filter_map(|o| {
                        let c = Column::from_values(&o.values)?;
                        let section = structural::section(snapshot, c.section)?;
                        Some((o.id, self.block.frame.local(c.center(&section))))
                    })
                    .collect()
            })
            .collect()
    }

    /// Where the columns should stand, one for each crossing of the grid lines that has room.
    fn crossings(&mut self, lines: &[Vec<f64>; 2], half: f64) -> Vec<Want> {
        let mut wanted: Vec<Want> = Vec::new();
        for (i, &x) in lines[0].iter().enumerate() {
            for (j, &y) in lines[1].iter().enumerate() {
                let covered = self.block.levels.first().is_some_and(|l| l.covers([x, y]));
                if !covered {
                    continue;
                }
                let full = self.place([x, y], half);
                // Where the piers between the windows are too narrow, a slimmer column.
                let slim = if full.is_none_or(|f| !f.2) {
                    self.place([x, y], SLIM / 2.0).filter(|f| f.2)
                } else {
                    None
                };
                let Some((at, top, wall)) = slim.or(full) else {
                    self.finding("column_skipped", 1.0, 0.0, 0);
                    continue;
                };
                let want = Want {
                    at,
                    top,
                    wall,
                    line: [Some(i), Some(j)],
                    slim: slim.is_some(),
                };
                match wanted.iter_mut().find(|w| dist(w.at, at) < SAME_COLUMN) {
                    Some(other) if wall && !other.wall => *other = want,
                    Some(_) => {}
                    None => wanted.push(want),
                }
            }
        }
        wanted
    }

    /// A facade of windows without piers to stand on: its columns move inward as one line, so
    /// that the beams stay straight.
    fn set_back(&self, lines: &mut [Vec<f64>; 2]) {
        let half = self.num("column_min") / 2.0;
        for axis in 0..2 {
            let Some(last) = lines[axis].len().checked_sub(1).filter(|l| *l > 1) else {
                continue;
            };
            for (end, inward) in [(0, SET_BACK), (last, -SET_BACK)] {
                let (mut failed, mut all) = (0, 0);
                for &other in &lines[1 - axis] {
                    let mut at = [other; 2];
                    at[axis] = lines[axis][end];
                    if self.block.levels.first().is_some_and(|l| l.covers(at)) {
                        all += 1;
                        let near = self.place(at, half).filter(|f| f.2 && dist(f.0, at) < 1.0);
                        failed += usize::from(near.is_none());
                    }
                }
                if failed * 3 > all {
                    lines[axis][end] += inward;
                }
            }
        }
    }

    fn columns(&mut self, lines: &[Vec<f64>; 2], side: f64, section: &str) -> Vec<Post> {
        let half = side / 2.0;
        let standing = self.standing();
        let wanted = self.crossings(lines, half);
        let mut posts: Vec<Post> = Vec::new();
        // Columns that stand carry the scheme too.
        for (k, list) in standing.iter().enumerate() {
            for (id, at) in list {
                match posts.iter_mut().find(|p| dist(p.at, *at) < 0.3) {
                    Some(p) => p.top = p.top.max(k),
                    None => posts.push(Post {
                        at: *at,
                        line: [0, 1].map(|a| lines[a].iter().position(|v| (v - at[a]).abs() < 0.6)),
                        top: k,
                        refs: json!(id.to_string()),
                    }),
                }
            }
        }
        let had = posts.len();
        for Want {
            at,
            top,
            line,
            slim,
            ..
        } in wanted
        {
            if posts.iter().take(had).any(|p| dist(p.at, at) < SAME_COLUMN) {
                continue;
            }
            let name = format!("structure.{}.{}", self.index, posts.len());
            // A slim column is as deep as it takes, across the wall it stands in.
            let deep = up(side * side / SLIM, 0.05).clamp(SLIM, 0.8);
            let upright = slim && self.runs_along_y(at);
            let section = if slim {
                format!("{:.0}x{:.0}", SLIM * 100.0, deep * 100.0)
            } else {
                section.to_owned()
            };
            let flush = self.flush(at, if slim { [SLIM, deep] } else { [side, side] });
            for k in 0..=top {
                let Some(level) = self.block.levels.get(k) else {
                    continue;
                };
                let mut params = json!({
                    "storey": level.id.to_string(),
                    "at": self.block.frame.world(flush),
                    "section": section,
                });
                if !level.roofed
                    && let Some(map) = params.as_object_mut()
                {
                    map.insert("height".into(), json!(level.height));
                }
                if upright && let Some(map) = params.as_object_mut() {
                    map.insert("rotation".into(), json!("90"));
                }
                let mut step = Step::new("archbuilder.column.create", params).optional();
                if k == 0 {
                    step = step.bind(name.clone(), "member");
                }
                self.out.steps.push(step);
                self.columns += 1;
            }
            posts.push(Post {
                at: flush,
                line,
                top,
                refs: reference(name),
            });
        }
        posts
    }

    /// The point moved inward so that a column wider than the facade wall stands flush outside.
    fn flush(&self, at: P, size: [f64; 2]) -> P {
        let mut at = at;
        let mut done = [false; 2];
        let Some(level) = self.block.levels.first() else {
            return at;
        };
        for w in &level.walls {
            let (along, across) = w.project(at);
            let Some(inward) = w.inward else { continue };
            let axis = usize::from(inward[1].abs() > inward[0].abs());
            if across < 0.05 && along > -0.3 && along < w.length() + 0.3 && !done[axis] {
                // The depth goes across the wall.
                let shift = ((size[1] - w.thickness) / 2.0).max(0.0);
                let moved = [at[0] + inward[0] * shift, at[1] + inward[1] * shift];
                // Not into an opening.
                if self
                    .block
                    .levels
                    .iter()
                    .all(|l| Self::fits(l, moved, size[0] / 2.0).is_some())
                {
                    at = moved;
                    done[axis] = true;
                }
            }
        }
        at
    }

    /// Whether the wall at the point runs along y.
    fn runs_along_y(&self, at: P) -> bool {
        self.block.levels.first().is_some_and(|l| {
            l.walls.iter().any(|w| {
                let (along, across) = w.project(at);
                across < w.thickness / 2.0
                    && along > 0.0
                    && along < w.length()
                    && w.dir()[1].abs() > 0.9
            })
        })
    }

    fn beams_between(&mut self, posts: &[Post], lines: &[Vec<f64>; 2], side: f64, section: &str) {
        let span_max = self.num("span_max");
        for k in 0..self.block.levels.len() {
            let Some(level) = self.block.levels.get(k) else {
                continue;
            };
            // A storey that has beams keeps them as they are.
            if !spatial::children(self.scene.snapshot, types::BEAM, level.id).is_empty() {
                continue;
            }
            // Along x the line across y is shared, and the other way around.
            for (axis, along) in [(1, 0), (0, 1)] {
                for line in 0..lines[axis].len() {
                    let mut on: Vec<&Post> = posts
                        .iter()
                        .filter(|p| p.line[axis] == Some(line) && p.top >= k)
                        .collect();
                    on.sort_by(|a, b| a.at[along].total_cmp(&b.at[along]));
                    for pair in on.windows(2) {
                        let [a, b] = [pair[0].at, pair[1].at];
                        let span = dist(a, b);
                        let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                        if span < side + 0.1 || !level.covers(middle) {
                            continue;
                        }
                        self.longest = self.longest.max(span);
                        if span > span_max * 1.1 {
                            self.finding("long_span", span, span_max, k);
                        }
                        if span <= 15.0 {
                            self.beam(level, a, b, section, true);
                        }
                    }
                }
            }
        }
    }

    /// Pads under the columns, or one raft when the building is tall or the pads would meet.
    fn foundations(&mut self, posts: &[Post], load: f64) -> &'static str {
        let snapshot = self.scene.snapshot;
        let Some(ground) = self.block.levels.first() else {
            return "none";
        };
        let there: Vec<Foundation> = spatial::children(snapshot, types::FOUNDATION, ground.id)
            .iter()
            .filter_map(|o| Foundation::from_values(&o.values))
            .collect();
        if there.iter().any(|f| f.kind == FoundationKind::Raft) {
            return "raft";
        }
        let pad = up((load / self.num("soil_bearing")).sqrt(), 0.1).max(1.0);
        let bare: Vec<&Post> = posts
            .iter()
            .filter(|p| {
                !there.iter().any(|f| {
                    f.column.is_some_and(|c| p.refs == json!(c.to_string()))
                        || dist(self.block.frame.local(f.at), p.at) < 0.5
                })
            })
            .collect();
        if bare.is_empty() {
            return "pads";
        }
        let (low, high) = ground.bounds();
        let area = (high[0] - low[0]) * (high[1] - low[1]);
        let meet = posts.iter().enumerate().any(|(i, a)| {
            posts
                .iter()
                .skip(i + 1)
                .any(|b| (a.at[0] - b.at[0]).abs() < pad && (a.at[1] - b.at[1]).abs() < pad)
        });
        #[allow(clippy::cast_precision_loss, reason = "counts")]
        let (storeys, covered) = (
            self.block.levels.len() as f64,
            posts.len() as f64 * pad * pad,
        );
        if there.is_empty() && (storeys >= self.num("raft_storeys") || covered > area / 2.0 || meet)
        {
            // The ground slab, not the paving around the building.
            let slab = spatial::children(snapshot, types::FLOOR, ground.id)
                .iter()
                .filter_map(|o| FloorOutline::of(snapshot, o))
                .filter_map(|f| f.boundary.loops.into_iter().next())
                .filter(|l| {
                    l.iter().all(|p| {
                        let p = self.block.frame.local(*p);
                        (0..2).all(|a| p[a] > low[a] - 1.0 && p[a] < high[a] + 1.0)
                    })
                })
                .max_by(|a, b| ring(a).total_cmp(&ring(b)));
            let points = slab.unwrap_or_else(|| {
                let (a, b) = ([low[0] - 0.5, low[1] - 0.5], [high[0] + 0.5, high[1] + 0.5]);
                [a, [b[0], a[1]], b, [a[0], b[1]]]
                    .map(|p| self.block.frame.world(p))
                    .to_vec()
            });
            self.footings = 1;
            self.push(
                "archbuilder.raft.create",
                json!({
                    "storey": ground.id.to_string(),
                    "points": points,
                    "thickness": up(storeys * 0.1, 0.05).clamp(0.4, 1.5),
                }),
            );
            return "raft";
        }
        self.footings = bare.len();
        let hosts: Vec<&Value> = bare.iter().map(|p| &p.refs).collect();
        self.push(
            "archbuilder.footing.under_columns",
            json!({
                "storey": ground.id.to_string(),
                "hosts": hosts,
                "width": pad,
                "length": pad,
                "thickness": up(pad / 4.0, 0.05).max(0.5),
            }),
        );
        "pads"
    }
}

/// The cheapest run of lines from the first candidate to the last: each candidate costs something,
/// and so does each bay by how far it is from the spans wanted.
fn cheapest(at: &[(f64, f64)], [min, ideal, max]: [f64; 3]) -> Vec<f64> {
    let gap = |g: f64| {
        let over = if g > max {
            100.0 + 50.0 * (g - max)
        } else {
            0.0
        };
        let under = if g < min { 3.0 * (min - g) } else { 0.0 };
        // A constant per bay, so that lines are not added for their own sake.
        (g - ideal).powi(2) / 4.0 + over + under + 2.0
    };
    let mut best: Vec<(f64, usize)> = vec![(0.0, 0)];
    for j in 1..at.len() {
        let found = (0..j)
            .map(|i| (best[i].0 + gap(at[j].0 - at[i].0) + at[j].1, i))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or((0.0, 0));
        best.push(found);
    }
    let mut lines = Vec::new();
    let mut k = at.len() - 1;
    loop {
        lines.push(at[k].0);
        if k == 0 {
            break;
        }
        k = best[k].1;
    }
    lines.reverse();
    lines
}

fn ring(points: &[[f64; 2]]) -> f64 {
    let next = points.iter().cycle().skip(1);
    let twice: f64 = points
        .iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    twice.abs() / 2.0
}

fn up(value: f64, step: f64) -> f64 {
    ((value / step - 1.0e-6).ceil() * step * 100.0).round() / 100.0
}

/// The beams of a storey, turned.
fn beams_of(scene: &Scene<'_>, block: &Block, level: &Level) -> Vec<[P; 2]> {
    spatial::children(scene.snapshot, types::BEAM, level.id)
        .iter()
        .filter_map(|o| Beam::from_values(&o.values))
        .map(|b| [b.start, b.end].map(|p| block.frame.local(p)))
        .collect()
}

fn same(a: [P; 2], b: [P; 2]) -> bool {
    let near = |p, q| dist(p, q) < 0.3;
    (near(a[0], b[0]) && near(a[1], b[1])) || (near(a[0], b[1]) && near(a[1], b[0]))
}

/// The shorter side of the widest room on the wall.
fn span_beside(level: &Level, w: &read::Seg) -> f64 {
    let m = w.at(w.length() / 2.0);
    let d = w.dir();
    level
        .rooms
        .iter()
        .filter(|r| {
            [-1.0, 1.0].iter().any(|s| {
                let out = (w.thickness / 2.0 + 0.2) * s;
                inside(&r.polygon, [m[0] - d[1] * out, m[1] + d[0] * out])
            })
        })
        .map(|r| {
            let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for p in &r.polygon {
                low = [low[0].min(p[0]), low[1].min(p[1])];
                high = [high[0].max(p[0]), high[1].max(p[1])];
            }
            (high[0] - low[0]).min(high[1] - low[1])
        })
        .fold(0.0, f64::max)
}
