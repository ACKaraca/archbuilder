//! A preliminary load-bearing scheme: columns, beams and footings or a raft for a frame; strip
//! footings and ring beams for a small house that stands on its walls. Sizes are rules of thumb
//! from the `structure.*` values of the rule set; an engineer has to check them.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use arc_base::{ObjectId, Result};
use arc_doc::Object;
use archbuilder_model::element_type::{self, TypeKind};
use archbuilder_model::floor::Derived as FloorOutline;
use archbuilder_model::foundation::{Foundation, FoundationKind};
use archbuilder_model::structural::{self, Beam, Column};
use archbuilder_model::{phase, spatial, types};
use serde_json::{Value, json};

use super::read::{self, Block, Level, P, dist, inside, rectangles};
use super::{Completion, Scene};
use crate::plan::{Finding, Severity, Use};
use crate::steps::{Step, reference};

/// Wall lines closer than this are one grid line.
const SAME_LINE: f64 = 0.35;
/// A column that stands is taken for the one this scheme would put within this distance.
const SAME_COLUMN: f64 = 1.5;
/// The width of a column that hides in a wall.
const SLIM: f64 = 0.25;
/// How far from its crossing a column may move along a grid line.
const MOVE: f64 = 3.5;
/// Interior walls at least this thick carry floors in a wall-bearing house.
pub(crate) const BEARING: f64 = 0.15;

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
            dwelling: block.dwelling(),
            footings: 0,
            longest: 0.0,
            stood: RefCell::default(),
            wings: Vec::new(),
            reach: [Vec::new(), Vec::new()],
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
    /// Whether people live in the building: its columns hide in the walls.
    dwelling: bool,
    footings: usize,
    longest: f64,
    /// What `stands` found, for moving lines asks about the same places again and again.
    stood: RefCell<Stood>,
    /// The rectangles the ground storey is made of.
    wings: Vec<(P, P)>,
    /// For each grid line, the stretches of the other axis it runs over.
    reach: [Vec<Vec<(f64, f64)>>; 2],
}

/// By place, size and leave: the highest storey, and on how many no wall holds the column.
type Stood = HashMap<[i64; 5], Option<(usize, usize)>>;

/// The lines, by axis and number, that do not move.
type Fixed = BTreeSet<(usize, usize)>;

/// Long and short sides: `[lower, upper storeys][outer, inner columns]`.
type Sizes = [[[f64; 2]; 2]; 2];

/// Where the columns go.
struct Layout {
    sizes: Sizes,
    posts: Vec<Post>,
    /// The crossings no column stands near.
    skipped: usize,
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
    /// The floor area whose load it carries on each storey.
    area: f64,
    /// Whether it stands already.
    stands: bool,
    /// Whether it has the section of the inner columns.
    inner: bool,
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
        let mut lines = self.grids();
        let storeys = self.block.levels.len();
        // Lines move as a whole, so that every row of columns and every beam stays straight.
        // A line in a facade stays there, or just behind its glass.
        // Where a facade is mostly glass its line may have to stand just behind it.
        let choices = [false, true].map(|behind| {
            let mut lines = lines.clone();
            let fixed = self.settle_facades(&mut lines, behind);
            self.align(&mut lines, &fixed);
            (lines, fixed)
        });
        let Layout {
            sizes,
            posts,
            skipped,
        } = self.settle(&mut lines, choices);
        for _ in 0..skipped {
            self.finding("column_skipped", 1.0, 0.0, 0);
        }
        let sections = self.columns(&sizes, &posts);
        let beams = self.beams_between(&posts, &lines);
        let foundation = self.foundations(&posts, storeys);
        #[allow(clippy::cast_precision_loss, reason = "a storey count")]
        let tall = storeys as f64 > self.num("shear_storeys");
        let shear = if tall { self.shear_walls() } else { 0 };
        json!({
            "shear_walls": shear,
            "column_sections": sections,
            "beam_sections": beams,
            "foundation": foundation,
        })
    }

    /// The columns on the lines, with or without those that stand.
    fn layout(&self, lines: &[Vec<f64>; 2], standing: bool) -> Layout {
        let sizes = self.sizes(lines);
        let (mut posts, had) = if standing {
            self.standing_posts(lines)
        } else {
            (Vec::new(), 0)
        };
        let crossings = self.crossings(lines, &sizes, &mut posts, had);
        let skipped = self.substitutes(lines, &sizes, &mut posts, &crossings);
        // A column moved along one line may still stand on another, and carries that one too.
        for post in &mut posts {
            for (a, on) in lines.iter().enumerate() {
                if post.line[a].is_none() {
                    post.line[a] = on.iter().position(|v| (v - post.at[a]).abs() < 0.001);
                }
            }
        }
        self.close_gaps(lines, &sizes, &mut posts);
        self.prune(lines, &mut posts);
        Layout {
            sizes,
            posts,
            skipped,
        }
    }

    /// Takes out the columns beside a crossing that no span needs.
    fn prune(&self, lines: &[Vec<f64>; 2], posts: &mut Vec<Post>) {
        let (_, excess) = self.wide(lines, posts);
        for i in (0..posts.len()).rev() {
            let post = &posts[i];
            let inside = (0..2).any(|a| {
                post.line[a].is_some_and(|line| {
                    post.line[1 - a].is_none()
                        && !post.stands
                        && Self::on_line(posts, a, line, 0).windows(3).any(|w| {
                            std::ptr::eq(w[1], post) && dist(w[0].at, w[2].at) <= self.limit()
                        })
                })
            });
            if !inside {
                continue;
            }
            let taken = posts.remove(i);
            if self.wide(lines, posts).1 > excess + 0.01 {
                posts.insert(i, taken);
            }
        }
    }

    /// The lines that still have a span that is too wide, and by how much in total.
    fn wide(&self, lines: &[Vec<f64>; 2], posts: &[Post]) -> (Vec<[usize; 2]>, f64) {
        let limit = self.limit() + 0.01;
        let mut bad = Vec::new();
        let mut excess = 0.0;
        for (k, level) in self.block.levels.iter().enumerate() {
            for (axis, fixed) in lines.iter().enumerate() {
                for line in 0..fixed.len() {
                    for pair in Self::on_line(posts, axis, line, k).windows(2) {
                        let span = dist(pair[0].at, pair[1].at);
                        if span > limit && covered(level, pair[0].at, pair[1].at) {
                            excess += span - limit;
                            if !bad.contains(&[axis, line]) {
                                bad.push([axis, line]);
                            }
                        }
                    }
                }
            }
        }
        (bad, excess)
    }

    /// Chooses where the lines go and what stands on them. Facade lines do not stay where holding
    /// them leaves a span too wide. The choice is made without the columns that stand, so that a
    /// later run finds the same one and adds nothing.
    // shortcut: hand-drawn columns do not sway whether facade lines hold, weigh them when
    // partial frames ask
    fn settle(&self, lines: &mut [Vec<f64>; 2], choices: [([Vec<f64>; 2], Fixed); 2]) -> Layout {
        let trial = |mut trial: [Vec<f64>; 2], fixed: &Fixed| {
            let layout = self.repair(&mut trial, fixed, false);
            #[allow(clippy::cast_precision_loss, reason = "a count")]
            let cost = self.wide(&trial, &layout.posts).1 + 100.0 * layout.skipped as f64;
            (cost, trial, layout)
        };
        let [(in_wall, fixed), (behind, held_behind)] = choices;
        *lines = in_wall.clone();
        let mut held = trial(in_wall, &fixed);
        if held.0 > 0.0 {
            let other = trial(behind.clone(), &held_behind);
            if other.0 < held.0 {
                *lines = behind;
                held = other;
            }
        }
        // Not where shear walls follow: they thicken walls, and a later run would choose anew.
        #[allow(clippy::cast_precision_loss, reason = "a storey count")]
        let tall = self.block.levels.len() as f64 > self.num("shear_storeys");
        if held.0 > 0.0 && !tall {
            let free = trial(lines.clone(), &Fixed::new());
            if free.0 < held.0 {
                held = free;
            }
        }
        let (_, plain, layout) = held;
        let (standing, had) = self.standing_posts(&plain);
        // The scheme stands already, as on a second run.
        let done = layout.posts.iter().all(|p| {
            standing
                .iter()
                .any(|s| s.top >= p.top && dist(s.at, p.at) < 0.05)
        });
        if had == 0 || done {
            *lines = plain;
            return if done {
                Layout {
                    posts: standing,
                    ..layout
                }
            } else {
                layout
            };
        }
        let added = |l: &Layout| l.posts.iter().filter(|p| !p.stands).count();
        // Columns drawn by hand may make other lines the better ones.
        let there = self.layout(&plain, true);
        let repaired = self.repair(lines, &fixed, true);
        if added(&there) <= added(&repaired) {
            *lines = plain;
            there
        } else {
            repaired
        }
    }

    /// Moves a whole line that has a span no column can cut, until no move helps.
    fn repair(&self, lines: &mut [Vec<f64>; 2], fixed: &Fixed, standing: bool) -> Layout {
        let score = |lines: &[Vec<f64>; 2], l: &Layout| {
            let (bad, excess) = self.wide(lines, &l.posts);
            #[allow(clippy::cast_precision_loss, reason = "a count")]
            (bad, excess + 100.0 * l.skipped as f64)
        };
        let mut best = self.layout(lines, standing);
        let (mut bad, mut cost) = score(lines, &best);
        for _ in 0..3 {
            let before = cost;
            for [axis, line] in bad.clone() {
                if fixed.contains(&(axis, line)) {
                    continue;
                }
                for step in [0.3, -0.3, 0.6, -0.6, 1.0, -1.0, 1.6, -1.6, 2.4, -2.4] {
                    let mut moved = lines.clone();
                    let v = moved[axis][line] + step;
                    let outer =
                        (line == 0 && step < 0.0) || (line + 1 == moved[axis].len() && step > 0.0);
                    let crowded = moved[axis]
                        .iter()
                        .enumerate()
                        .any(|(k, o)| k != line && (o - v).abs() < 1.8);
                    if outer || crowded {
                        continue;
                    }
                    moved[axis][line] = (v * 1000.0).round() / 1000.0;
                    let found = self.layout(&moved, standing);
                    let (still, now) = score(&moved, &found);
                    if now < cost - 0.01 {
                        (best, bad, cost) = (found, still, now);
                        *lines = moved;
                        break;
                    }
                }
            }
            if cost >= before {
                break;
            }
        }
        best
    }

    /// Makes the inner walls around the stairs and elevators of a tall building shear walls of
    /// concrete; how many are new.
    fn shear_walls(&mut self) -> usize {
        let snapshot = self.scene.snapshot;
        let (name, material) = if self.scene.turkish {
            ("Perde duvar 25", "Beton")
        } else {
            ("Shear wall 25", "Concrete")
        };
        let there = element_type::of_kind(snapshot, TypeKind::Wall)
            .into_iter()
            .find(|t| element_type::name(t) == name);
        let mut walls = BTreeSet::new();
        for level in &self.block.levels {
            for w in level.walls.iter().filter(|w| w.whole && w.inward.is_none()) {
                let m = w.at(w.length() / 2.0);
                let d = w.dir();
                let core = [-1.0, 1.0].iter().any(|s| {
                    let out = (w.thickness / 2.0 + 0.3) * s;
                    let p = [m[0] - d[1] * out, m[1] + d[0] * out];
                    level.voids.iter().any(|(use_, outline)| {
                        matches!(use_, Use::Stair | Use::Elevator) && inside(outline, p)
                    }) || level
                        .rooms
                        .iter()
                        .any(|r| matches!(r.use_, Use::Stair | Use::Elevator) && r.contains(p))
                });
                let has = |o: &Object| {
                    element_type::type_of(snapshot, TypeKind::Wall, &o.values)
                        .is_some_and(|t| element_type::name(&t) == name)
                };
                if core && !spatial::get(snapshot, w.id).is_some_and(|o| has(&o)) {
                    walls.insert(w.id);
                }
            }
        }
        let Some(&first) = walls.first() else {
            return 0;
        };
        let type_ref = if let Some(t) = there {
            json!(t.id.to_string())
        } else {
            // A copy of the type of one of the walls, for only a copy makes a new type.
            let Some(from) = spatial::get(snapshot, first)
                .and_then(|o| element_type::type_of(snapshot, TypeKind::Wall, &o.values))
            else {
                return 0;
            };
            let key = format!("structure.shear.{}", self.index);
            self.out.steps.push(
                Step::new(
                    "archbuilder.type.duplicate",
                    json!({"type": from.id.to_string(), "name": name}),
                )
                .optional()
                .bind(key.clone(), "type"),
            );
            self.push(
                "archbuilder.type.set",
                json!({
                    "type": reference(key.clone()),
                    "layers": [{"function": "structure", "material": material, "thickness": 0.25}],
                    "core": [0, 1],
                    "exposure": "interior",
                    "load_bearing": true,
                }),
            );
            reference(key)
        };
        let ids: Vec<String> = walls.iter().map(ToString::to_string).collect();
        self.push(
            "archbuilder.type.assign",
            json!({"type": type_ref, "objects": ids}),
        );
        ids.len()
    }

    /// The widest a span may be: less where people live, for floors stay thinner.
    fn limit(&self) -> f64 {
        self.num("span_max") * if self.dwelling { 1.0 } else { 1.2 }
    }

    /// The grid lines of every wing: each wing has its own, and they end where it ends.
    fn grids(&mut self) -> [Vec<f64>; 2] {
        let ground = self.block.levels.first();
        self.wings = ground.map_or_else(Vec::new, |level| {
            let outer = level.walls.iter().filter(|w| w.inward.is_some());
            let marks: Vec<P> = outer.flat_map(|w| [w.a, w.b]).collect();
            // The middle of a cell may be a wall, which no room covers.
            rectangles(marks.iter(), |p| {
                [[0.0, 0.0], [0.4, 0.3], [-0.3, -0.4]]
                    .iter()
                    .any(|d| level.covers([p[0] + d[0], p[1] + d[1]]))
            })
        });
        // A sliver beside a step of the facade is no wing.
        self.wings
            .retain(|(low, high)| (high[0] - low[0]).min(high[1] - low[1]) > 3.0);
        if self.wings.is_empty() {
            self.wings = ground.map(Level::bounds).into_iter().collect();
        }
        let mut lines = [Vec::new(), Vec::new()];
        for axis in [0, 1] {
            let mut found: Vec<(f64, (f64, f64))> = self
                .wings
                .iter()
                .flat_map(|&wing| {
                    let along = (wing.0[1 - axis], wing.1[1 - axis]);
                    self.grid(axis, wing).into_iter().map(move |v| (v, along))
                })
                .collect();
            found.sort_by(|a, b| a.0.total_cmp(&b.0));
            self.reach[axis].clear();
            for (v, along) in found {
                if lines[axis].last().is_some_and(|l| v - l < SAME_LINE) {
                    if let Some(r) = self.reach[axis].last_mut() {
                        r.push(along);
                    }
                } else {
                    lines[axis].push(v);
                    self.reach[axis].push(vec![along]);
                }
            }
        }
        lines
    }

    /// Whether line `i` of the axis runs past `v` of the other axis.
    fn reaches(&self, axis: usize, i: usize, v: f64) -> bool {
        self.reach[axis]
            .get(i)
            .is_none_or(|r| r.iter().any(|s| v > s.0 - 0.6 && v < s.1 + 0.6))
    }

    /// The lines that are there beside the crossing at `at`, for each axis.
    fn around(&self, lines: &[Vec<f64>; 2], at: P) -> [(Option<f64>, Option<f64>); 2] {
        [0, 1].map(|a| {
            let near = lines[a]
                .iter()
                .enumerate()
                .filter(|(i, _)| self.reaches(a, *i, at[1 - a]))
                .map(|(_, v)| *v);
            let before = near.clone().filter(|v| *v < at[a] - 0.01).last();
            let after = near.clone().find(|v| *v > at[a] + 0.01);
            (before, after)
        })
    }

    /// Whether the crossing is not on an outer line.
    fn inner(&self, lines: &[Vec<f64>; 2], index: [usize; 2]) -> bool {
        let at = [lines[0][index[0]], lines[1][index[1]]];
        self.around(lines, at)
            .iter()
            .all(|n| n.0.is_some() && n.1.is_some())
    }

    /// The floor a column at the crossing `[i, j]` of the lines carries.
    fn area_at(&self, lines: &[Vec<f64>; 2], index: [usize; 2]) -> f64 {
        let at = [lines[0][index[0]], lines[1][index[1]]];
        let around = self.around(lines, at);
        let half = |a: usize| {
            let (before, after) = around[a];
            let width = before.map_or(0.0, |v| at[a] - v) + after.map_or(0.0, |v| v - at[a]);
            (width / 2.0).clamp(1.0, 8.0)
        };
        half(0) * half(1)
    }

    /// The grid positions of a wing across axis `axis`: along the walls, at sensible spans.
    fn grid(&self, axis: usize, (from, to): (P, P)) -> Vec<f64> {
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
                let o = 1 - axis;
                let within = w.a[o].max(w.b[o]).min(to[o]) - w.a[o].min(w.b[o]).max(from[o]);
                let v = (w.a[axis] + w.b[axis]) / 2.0;
                if w.dir()[axis].abs() < 0.05
                    && within > 0.3
                    && v > from[axis] - 0.3
                    && v < to[axis] + 0.3
                {
                    walls.push((v, within));
                    low = low.min(w.a[axis]);
                    high = high.max(w.a[axis]);
                }
            }
        }
        if !low.is_finite() || high - low < 0.5 {
            (low, high) = (from[axis], to[axis]);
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

    /// Whether a column of half sizes `half` may stand at `p` on the storey; and whether a wall
    /// is there.
    fn fits(level: &Level, p: P, half: [f64; 2], strict: bool) -> Option<bool> {
        let mut on_wall = false;
        for w in &level.walls {
            let (along, across) = w.project(p);
            let x = w.dir()[0].abs() > 0.7;
            let (long, short) = if x {
                (half[0], half[1])
            } else {
                (half[1], half[0])
            };
            let length = w.length();
            // The doorway and the floor a person needs before and behind it.
            let blocked = w.holes.iter().any(|h| {
                let clear = if h.window { 0.02 } else { 0.1 };
                let beside = along > h.from - long - clear && along < h.to + long + clear;
                let reach = if h.window {
                    0.0
                } else {
                    (h.to - h.from).min(1.0)
                };
                beside && across < w.thickness / 2.0 + short + reach
            });
            if blocked {
                return None;
            }
            if across < w.thickness / 2.0 + short
                && along > -long - w.thickness
                && along < length + long + w.thickness
            {
                on_wall = true;
                // Not past the outer face of the facade.
                if let Some(inward) = w.inward {
                    let q = w.nearest(p);
                    let inside = (p[0] - q[0]) * inward[0] + (p[1] - q[1]) * inward[1];
                    // A column may stand a few centimeters proud of the face.
                    if across < 0.6 && inside < short - w.thickness / 2.0 - 0.06 {
                        return None;
                    }
                }
            }
        }
        for (_, outline) in &level.voids {
            if inside(outline, p) && level.wall_gap(p) >= 0.05 {
                return None;
            }
        }
        if !on_wall && strict {
            // Free only where a floor is one open space, and not beside a wall it could stand in.
            let open = level.rooms.is_empty()
                || level.rooms.iter().any(|r| {
                    matches!(
                        r.use_,
                        Use::Shop | Use::OpenOffice | Use::Lobby | Use::Waiting | Use::MultiPurpose
                    ) && r.contains(p)
                });
            if !open || level.wall_gap(p) < 1.2 {
                return None;
            }
        }
        // A narrow corridor stays free; a wide hall can take a column.
        if !on_wall
            && level.wall_gap(p) < 1.5
            && level
                .rooms
                .iter()
                .any(|r| r.use_ == Use::Corridor && r.contains(p))
        {
            return None;
        }
        // Not through a sanitary object or in front of its pipes.
        let through = level
            .fixtures
            .iter()
            .any(|f| (f[0] - p[0]).abs() < half[0] + 0.15 && (f[1] - p[1]).abs() < half[1] + 0.15);
        (!(through && strict)).then_some(on_wall)
    }

    /// The long and short side of a column of `area` square meters of floor over `floors`
    /// storeys: a slim one in a dwelling, else a square one.
    fn section(&self, area: f64, floors: usize) -> [f64; 2] {
        #[allow(clippy::cast_precision_loss, reason = "a storey count")]
        let need = area * self.num("floor_load") * floors as f64 / self.num("concrete_stress");
        let least = self.num("column_min");
        if !self.dwelling {
            return [up(need.sqrt(), 0.05).max(least); 2];
        }
        let long = up(need / SLIM, 0.05).clamp(least, 0.9);
        let short = if long < 0.9 {
            SLIM
        } else {
            up(need / long, 0.05).max(SLIM)
        };
        [long, short]
    }

    /// The four sections of the building: `[upper][inner]`, for the lower and upper storeys and
    /// for the outer and inner columns.
    fn sizes(&self, lines: &[Vec<f64>; 2]) -> Sizes {
        let mut area: [f64; 2] = [1.0, 1.0];
        for i in 0..lines[0].len() {
            for j in 0..lines[1].len() {
                let inner = usize::from(self.inner(lines, [i, j]));
                area[inner] = area[inner].max(self.area_at(lines, [i, j]));
            }
        }
        let storeys = self.block.levels.len();
        [storeys, storeys - storeys / 2].map(|floors| area.map(|a| self.section(a, floors)))
    }

    /// The half sizes along x and y of a column at `p`, turned along the wall it stands in, and
    /// whether that turns it.
    fn turned(&self, p: P, [long, short]: [f64; 2]) -> ([f64; 2], bool) {
        let along_y = self.block.levels.first().is_some_and(|l| {
            l.walls
                .iter()
                .find(|w| {
                    let (along, across) = w.project(p);
                    across < w.thickness / 2.0 && along > -0.2 && along < w.length() + 0.2
                })
                .is_some_and(|w| w.dir()[1].abs() > 0.7)
        });
        if along_y && long > short {
            ([short / 2.0, long / 2.0], true)
        } else {
            ([long / 2.0, short / 2.0], false)
        }
    }

    /// The highest storey a column of `section` at `p` reaches, and on how many of its storeys no
    /// wall holds it; `None` when it may not stand there.
    fn stands_at(&self, p: P, section: [f64; 2], strict: bool) -> Option<(usize, usize)> {
        #[allow(clippy::cast_possible_truncation, reason = "millimeters of a building")]
        let [x, y, long, short] =
            [p[0], p[1], section[0], section[1]].map(|v| (v * 10_000.0).round() as i64);
        let key = [x, y, long, short, i64::from(strict)];
        if let Some(found) = self.stood.borrow().get(&key) {
            return *found;
        }
        let found = self.try_stand(p, section, strict);
        self.stood.borrow_mut().insert(key, found);
        found
    }

    fn try_stand(&self, p: P, section: [f64; 2], strict: bool) -> Option<(usize, usize)> {
        let half = self.turned(p, section).0;
        let mut count = 0;
        let mut off = 0;
        for level in &self.block.levels {
            // In a room or in a wall, never beside the facade.
            let there = level.covers(p)
                && (level.wall_gap(p) < 0.02
                    || level.rooms.is_empty()
                    || level.rooms.iter().any(|r| r.contains(p)));
            if !there {
                break;
            }
            off += usize::from(!Self::fits(level, p, half, strict)?);
            count += 1;
        }
        (count > 0).then(|| (count - 1, off))
    }

    /// Puts each grid line that follows a facade in that wall, or with `behind` against it
    /// inside where it is mostly openings; these lines, which then stay.
    fn settle_facades(&self, lines: &mut [Vec<f64>; 2], behind: bool) -> Fixed {
        let mut fixed = Fixed::new();
        // The short side of the outer columns, which have to clear the glass.
        let short = self.sizes(lines)[0][0][1];
        let Some(ground) = self.block.levels.first() else {
            return fixed;
        };
        for (axis, list) in lines.iter_mut().enumerate() {
            for (i, v) in list.iter_mut().enumerate() {
                let along: Vec<&read::Seg> = ground
                    .walls
                    .iter()
                    .filter(|w| w.dir()[axis].abs() < 0.05 && (w.a[axis] - *v).abs() < 1.8)
                    .filter(|w| w.inward.is_some())
                    .collect();
                let length: f64 = along.iter().map(|w| w.length()).sum();
                let Some(&w) = along
                    .iter()
                    .max_by(|a, b| a.length().total_cmp(&b.length()))
                else {
                    continue;
                };
                if length < 4.0 {
                    // A long inner wall holds its line too: doors are passed by moving a column
                    // along it, not by leaving the wall.
                    let inner: Vec<&read::Seg> = ground
                        .walls
                        .iter()
                        .filter(|w| w.inward.is_none())
                        .filter(|w| w.dir()[axis].abs() < 0.05 && (w.a[axis] - *v).abs() < 1.2)
                        .collect();
                    let longest = inner
                        .iter()
                        .max_by(|a, b| a.length().total_cmp(&b.length()));
                    if let Some(w) = longest.filter(|w| w.length() > 8.0) {
                        *v = (w.a[axis] * 1000.0).round() / 1000.0;
                        fixed.insert((axis, i));
                    }
                    continue;
                }
                let open: f64 = w.holes.iter().map(|h| h.to - h.from).sum();
                let inset = match w.inward {
                    Some(inward) if behind && open > 0.4 * w.length() => {
                        inward[axis] * (w.thickness / 2.0 + short / 2.0 + 0.01)
                    }
                    _ => 0.0,
                };
                let to = ((w.a[axis] + inset) * 1000.0).round() / 1000.0;
                *v = to;
                fixed.insert((axis, i));
            }
        }
        fixed
    }

    /// Moves each grid line to where most of its columns may stand.
    fn align(&self, lines: &mut [Vec<f64>; 2], fixed: &Fixed) {
        for axis in [0, 1, 0, 1] {
            for i in 0..lines[axis].len() {
                if fixed.contains(&(axis, i)) {
                    continue;
                }
                let last = lines[axis].len() - 1;
                let was = lines[axis][i];
                let cost = |v: f64| {
                    let mut cost = 0.0;
                    for (j, &other) in lines[1 - axis].iter().enumerate() {
                        let mut p = [other; 2];
                        p[axis] = v;
                        if !self.block.levels.first().is_some_and(|l| l.covers(p)) {
                            continue;
                        }
                        let mut index = [j; 2];
                        index[axis] = i;
                        let section =
                            self.section(self.area_at(lines, index), self.block.levels.len());
                        cost += match self.stands_at(p, section, true) {
                            Some((_, off)) => f64::from(u8::from(off > 0)),
                            // Free in a room, as behind a ribbon of windows, beats no column.
                            None if self.stands_at(p, section, false).is_some() => 2.0,
                            None => 8.0,
                        };
                    }
                    cost
                };
                let mut best = (cost(was), was);
                for step in 1..=40 {
                    for v in [was + f64::from(step) * 0.05, was - f64::from(step) * 0.05] {
                        let crowded = lines[axis]
                            .iter()
                            .enumerate()
                            .any(|(k, o)| k != i && (o - v).abs() < 1.8);
                        // The outer lines only move inward.
                        if crowded || (i == 0 && v < was) || (i == last && v > was) {
                            continue;
                        }
                        let found = cost(v) + (v - was).abs() * 0.8;
                        if found < best.0 {
                            best = (found, v);
                        }
                    }
                }
                lines[axis][i] = (best.1 * 1000.0).round() / 1000.0;
            }
        }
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

    /// The columns that stand carry the scheme too; and how many they are.
    fn standing_posts(&self, lines: &[Vec<f64>; 2]) -> (Vec<Post>, usize) {
        let mut posts: Vec<Post> = Vec::new();
        for (k, list) in self.standing().iter().enumerate() {
            for (id, at) in list {
                match posts.iter_mut().find(|p| dist(p.at, *at) < 0.3) {
                    Some(p) => p.top = p.top.max(k),
                    None => posts.push(Post {
                        at: *at,
                        // As near as a new one: a column beside a line is not on it in either run.
                        line: [0, 1]
                            .map(|a| lines[a].iter().position(|v| (v - at[a]).abs() < 0.01)),
                        top: k,
                        refs: json!(id.to_string()),
                        area: 25.0,
                        stands: true,
                        inner: true,
                    }),
                }
            }
        }
        let had = posts.len();
        (posts, had)
    }

    fn post(&self, at: P, line: [Option<usize>; 2], top: usize, area: f64, n: usize) -> Post {
        Post {
            inner: true,
            at,
            line,
            top,
            refs: reference(format!("structure.{}.{n}", self.index)),
            area,
            stands: false,
        }
    }

    /// A column at each crossing of the grid lines where one may stand; the other crossings.
    fn crossings(
        &self,
        lines: &[Vec<f64>; 2],
        sizes: &Sizes,
        posts: &mut Vec<Post>,
        had: usize,
    ) -> Vec<[usize; 2]> {
        let mut skipped = Vec::new();
        for (i, &x) in lines[0].iter().enumerate() {
            for (j, &y) in lines[1].iter().enumerate() {
                let at = [x, y];
                let covered = self.block.levels.first().is_some_and(|l| l.covers(at));
                if !covered
                    || !self.reaches(0, i, y)
                    || !self.reaches(1, j, x)
                    || posts.iter().take(had).any(|p| dist(p.at, at) < SAME_COLUMN)
                {
                    continue;
                }
                let section = sizes[0][usize::from(self.inner(lines, [i, j]))];
                let set_back = || {
                    self.block.levels.first().is_some_and(|l| {
                        l.walls
                            .iter()
                            .any(|w| w.inward.is_some() && dist(at, w.nearest(at)) < 1.0)
                    })
                };
                let found = self
                    .stands_at(at, section, true)
                    .or_else(|| set_back().then(|| self.stands_at(at, section, false))?);
                match found {
                    Some((top, _)) => {
                        let area = self.area_at(lines, [i, j]);
                        posts.push(Post {
                            inner: self.inner(lines, [i, j]),
                            ..self.post(at, [Some(i), Some(j)], top, area, posts.len())
                        });
                    }
                    None => skipped.push([i, j]),
                }
            }
        }
        skipped
    }

    /// The place nearest `from` on the line of `axis` through `fixed`, between `low` and `high`
    /// along it, where a column may stand: in or beside a wall if it can, else free in a room.
    #[allow(clippy::too_many_arguments, reason = "a line, a range and a size")]
    fn beside(
        &self,
        axis: usize,
        fixed: f64,
        from: f64,
        [low, high]: [f64; 2],
        section: [f64; 2],
        posts: &[Post],
    ) -> Option<(P, usize, usize)> {
        // In a wall, else free where a floor is open, else free wherever it may stand.
        for tier in 0..3 {
            for step in 0..=300 {
                for sign in [1.0, -1.0] {
                    let o = from + sign * f64::from(step) * 0.05;
                    let mut at = [fixed; 2];
                    at[1 - axis] = (o * 1000.0).round() / 1000.0;
                    if o < low || o > high || posts.iter().any(|p| dist(p.at, at) < 1.0) {
                        continue;
                    }
                    if let Some((top, off)) = self.stands_at(at, section, tier < 2)
                        && (tier > 0 || off == 0)
                    {
                        return Some((at, top, tier));
                    }
                }
            }
        }
        None
    }

    /// For a crossing where no column may stand, one beside the opening or passage on one of its
    /// two lines.
    fn substitutes(
        &self,
        lines: &[Vec<f64>; 2],
        sizes: &Sizes,
        posts: &mut Vec<Post>,
        skipped: &[[usize; 2]],
    ) -> usize {
        let mut left = 0;
        for &index in skipped {
            let at = [lines[0][index[0]], lines[1][index[1]]];
            let section = sizes[0][usize::from(self.inner(lines, index))];
            if posts
                .iter()
                .any(|p| (0..2).any(|a| p.line[a] == Some(index[a]) && dist(p.at, at) < MOVE))
            {
                continue;
            }
            let found = [0, 1]
                .into_iter()
                .filter_map(|axis| {
                    let from = at[1 - axis];
                    let range = [from - MOVE, from + MOVE];
                    let (p, top, tier) =
                        self.beside(axis, at[axis], from, range, section, posts)?;
                    Some((axis, p, top, tier))
                })
                .min_by(|a, b| a.3.cmp(&b.3).then(dist(a.1, at).total_cmp(&dist(b.1, at))));
            match found {
                Some((axis, p, top, _)) => {
                    let mut line = [None; 2];
                    line[axis] = Some(index[axis]);
                    posts.push(Post {
                        inner: self.inner(lines, index),
                        ..self.post(p, line, top, self.area_at(lines, index), posts.len())
                    });
                }
                // Ribbon windows on both sides of a corner: just behind the glass.
                None => {
                    let steps = [0.0, 0.35, -0.35];
                    let behind = steps
                        .iter()
                        .flat_map(|x| steps.map(|y| [at[0] + x, at[1] + y]))
                        .find_map(|p| Some((p, self.stands_at(p, section, false)?.0)));
                    match behind {
                        Some((p, top)) => posts.push(Post {
                            inner: self.inner(lines, index),
                            ..self.post(
                                p,
                                [Some(index[0]), Some(index[1])],
                                top,
                                self.area_at(lines, index),
                                posts.len(),
                            )
                        }),
                        None => left += 1,
                    }
                }
            }
        }
        left
    }

    /// The columns of a line, in order.
    fn on_line(posts: &[Post], axis: usize, line: usize, storey: usize) -> Vec<&Post> {
        let mut on: Vec<&Post> = posts
            .iter()
            .filter(|p| p.line[axis] == Some(line) && p.top >= storey)
            .collect();
        on.sort_by(|a, b| a.at[1 - axis].total_cmp(&b.at[1 - axis]));
        on
    }

    /// Adds columns until no span of a grid line is wider than allowed.
    fn close_gaps(&self, lines: &[Vec<f64>; 2], sizes: &Sizes, posts: &mut Vec<Post>) {
        let limit = self.limit();
        let Some(ground) = self.block.levels.first() else {
            return;
        };
        for axis in [0, 1] {
            for (line, &fixed) in lines[axis].iter().enumerate() {
                loop {
                    let found = Self::on_line(posts, axis, line, 0)
                        .windows(2)
                        .find_map(|pair| {
                            let (a, b) = (pair[0].at, pair[1].at);
                            if dist(a, b) <= limit || !covered(ground, a, b) {
                                return None;
                            }
                            let o = 1 - axis;
                            let section = sizes[0][1];
                            let range = [a[o] + 1.0, b[o] - 1.0];
                            self.beside(
                                axis,
                                fixed,
                                f64::midpoint(a[o], b[o]),
                                range,
                                section,
                                posts,
                            )
                        });
                    let Some((p, top, _)) = found else {
                        break;
                    };
                    let mut on = [None; 2];
                    on[axis] = Some(line);
                    posts.push(self.post(p, on, top, 30.0, posts.len()));
                }
            }
        }
    }

    /// The steps of the new columns; the sizes used.
    fn columns(&mut self, sizes: &Sizes, posts: &[Post]) -> BTreeSet<String> {
        let mut sections = BTreeSet::new();
        let storeys = self.block.levels.len();
        for (n, post) in posts.iter().enumerate().filter(|p| !p.1.stands) {
            for (k, level) in self.block.levels.iter().enumerate().take(post.top + 1) {
                let size = sizes[usize::from(k >= storeys.div_ceil(2) && storeys > 1)]
                    [usize::from(post.inner)];
                let turned = self.turned(post.at, size).1;
                let section = format!("{:.0}x{:.0}", size[0] * 100.0, size[1] * 100.0);
                let mut params = json!({
                    "storey": level.id.to_string(),
                    "at": self.block.frame.world(post.at),
                    "section": section,
                });
                if let Some(map) = params.as_object_mut() {
                    if !level.roofed {
                        map.insert("height".into(), json!(level.height));
                    }
                    let turn = self.block.frame.turn()
                        + if turned {
                            std::f64::consts::FRAC_PI_2
                        } else {
                            0.0
                        };
                    if turn != 0.0 {
                        map.insert("rotation".into(), json!(turn));
                    }
                }
                let mut step = Step::new("archbuilder.column.create", params).optional();
                if k == 0 {
                    step = step.bind(format!("structure.{}.{n}", self.index), "member");
                }
                self.out.steps.push(step);
                self.columns += 1;
                sections.insert(section);
            }
        }
        sections
    }

    /// Beams between neighbouring columns of each line, their depth by their span; the sizes used.
    fn beams_between(&mut self, posts: &[Post], lines: &[Vec<f64>; 2]) -> BTreeSet<String> {
        let limit = self.limit();
        let mut sections = BTreeSet::new();
        for k in 0..self.block.levels.len() {
            let Some(level) = self.block.levels.get(k) else {
                continue;
            };
            // A storey that has beams keeps them as they are.
            if !spatial::children(self.scene.snapshot, types::BEAM, level.id).is_empty() {
                continue;
            }
            for axis in [1, 0] {
                for line in 0..lines[axis].len() {
                    for pair in Self::on_line(posts, axis, line, k).windows(2) {
                        let [a, b] = [pair[0].at, pair[1].at];
                        let span = dist(a, b);
                        if span < 0.6 || !covered(level, a, b) {
                            continue;
                        }
                        self.longest = self.longest.max(span);
                        if span > limit + 0.01 {
                            self.finding("long_span", span, limit, k);
                        }
                        if span <= 15.0 {
                            let section = match span {
                                s if s <= 5.4 => "30x45",
                                s if s <= 7.5 => "30x60",
                                _ => "30x75",
                            };
                            sections.insert(section.to_owned());
                            self.beam(level, a, b, section, true);
                        }
                    }
                }
            }
        }
        sections
    }

    /// Pads under the columns, or one raft when the building is tall or the pads would meet.
    fn foundations(&mut self, posts: &[Post], storeys: usize) -> &'static str {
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
        let (load, bearing) = (self.num("floor_load"), self.num("soil_bearing"));
        // The side of the pad under a column, for its floors and the ground slab.
        let side = |p: &Post| {
            #[allow(clippy::cast_precision_loss, reason = "a storey count")]
            let floors = (p.top + 2) as f64;
            up((p.area * load * floors / bearing).sqrt(), 0.1).max(1.0)
        };
        let bare: Vec<&Post> = posts
            .iter()
            .filter(|p| {
                !there.iter().any(|f| {
                    (p.stands && f.column.is_some_and(|c| p.refs == json!(c.to_string())))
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
            posts.iter().skip(i + 1).any(|b| {
                let apart = f64::midpoint(side(a), side(b));
                (a.at[0] - b.at[0]).abs() < apart && (a.at[1] - b.at[1]).abs() < apart
            })
        });
        let covered: f64 = posts.iter().map(|p| side(p).powi(2)).sum();
        #[allow(clippy::cast_precision_loss, reason = "a storey count")]
        let storeys = storeys as f64;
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
        let mut sizes: BTreeMap<String, (f64, Vec<&Value>)> = BTreeMap::new();
        for p in bare {
            let pad = side(p);
            sizes
                .entry(format!("{pad:.1}"))
                .or_insert((pad, Vec::new()))
                .1
                .push(&p.refs);
        }
        for (pad, hosts) in sizes.into_values() {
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
        }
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

/// Whether the storey reaches all the way from `a` to `b`: no beam crosses a court.
fn covered(level: &Level, a: P, b: P) -> bool {
    let n = (dist(a, b) / 0.5).ceil().max(1.0);
    let mut t = 1.0;
    while t < n {
        if !level.covers([a[0] + (b[0] - a[0]) * t / n, a[1] + (b[1] - a[1]) * t / n]) {
            return false;
        }
        t += 1.0;
    }
    true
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
                r.contains([m[0] - d[1] * out, m[1] + d[0] * out])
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
