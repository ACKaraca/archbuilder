//! A preliminary load-bearing scheme: columns, beams and footings or a raft for a frame; strip
//! footings and ring beams for a small house that stands on its walls. Sizes are rules of thumb
//! from the `structure.*` values of the rule set; an engineer has to check them.

mod frame;

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{ObjectId, Result};
use arc_doc::{Object, Snapshot};
use archbuilder_model::datum::Grid;
use archbuilder_model::element_type::{self, TypeKind};
use archbuilder_model::floor::Derived as FloorOutline;
use archbuilder_model::foundation::{Foundation, FoundationKind};
use archbuilder_model::model_view::{ModelView, ViewKind};
use archbuilder_model::structural::{self, Beam, Column};
use archbuilder_model::view::PlanView;
use archbuilder_model::{bodies, phase, spatial, types};
use serde_json::{Value, json};

use super::read::{self, Block, Level, P, dist, inside};
use super::{Completion, Scene};
use crate::plan::{Finding, Severity, Use};
use crate::steps::{Step, reference};
use frame::{Axis, Frame, Post, Spec, Standing};

/// Interior walls at least this thick carry floors in a wall-bearing house.
pub(crate) const BEARING: f64 = 0.15;
/// How far the axes go past the building when there are none to measure it from.
const PAST: f64 = 2.6;
/// How near the head of an axis may be to another or to the mark of a section, and how far it moves
/// out past them; meters on paper.
const MARK: f64 = 0.008;
const HEAD: f64 = 0.01;
/// An axis that stands is the one of the scheme within this distance.
const SAME_AXIS: f64 = 0.35;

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

/// A column under which a foundation goes: where it is and the identifier, or the name its step
/// binds.
struct Foot {
    at: P,
    refs: Value,
    /// Its storeys above the ground one, and the floor it carries on each.
    top: usize,
    area: f64,
    stands: bool,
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
                self.beam(level, [w.a, w.b], &section, None);
            }
        }
        json!({"strip_width_m": width, "ring_beams": "over the openings, on the bearing walls"})
    }

    /// A beam between columns with its mark, or without one on a wall.
    fn beam(&mut self, level: &Level, ends: [P; 2], section: &str, mark: Option<String>) {
        let [a, b] = ends.map(|p| self.block.frame.world(p));
        self.beams += 1;
        self.push(
            "archbuilder.beam.create",
            json!({
                "storey": level.id.to_string(),
                "start": a,
                "end": b,
                "z": level.height,
                "section": section,
                "cut_back": mark.is_some(),
                "name": mark,
            }),
        );
    }

    /// Columns where the axes along the walls cross, beams between them and their foundations.
    fn frame(&mut self) -> Value {
        // People who live in a building get thinner floors, and columns that hide in the walls.
        let dwelling = self.block.dwelling();
        let widest = self.num("span_max") * if dwelling { 1.0 } else { 1.125 };
        let spec = Spec {
            span: [self.num("span_min"), self.num("span_ideal"), widest],
            last: self.num("span_max") * 1.25,
            concrete: self.num("floor_load") / self.num("concrete_stress"),
            least: self.num("column_min"),
            slim: if dwelling { 0.25 } else { 0.3 },
        };
        let (ids, standing) = self.standing();
        // On a later run the scheme goes on from the axes the columns were put on.
        let mut grid = [Vec::new(), Vec::new()];
        for (_, [p, q]) in self.grids() {
            for a in (0..2).filter(|a| !standing.is_empty() && (p[*a] - q[*a]).abs() < 0.01) {
                let o = 1 - a;
                let reach = vec![(p[o].min(q[o]), p[o].max(q[o]))];
                grid[a].push(Axis { at: p[a], reach });
            }
        }
        let frame = frame::design(self.block, &spec, &standing, &grid);
        self.axes(&frame.axes, !standing.is_empty());
        let (sections, feet) = self.members(&frame, &ids);
        let beams = self.beams_between(&frame, &spec);
        let storeys = self.block.levels.len();
        let foundation = self.foundations(&feet, storeys);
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

    /// The columns that stand, each once from the ground up; with the lowest of each stack.
    fn standing(&self) -> (Vec<ObjectId>, Vec<Standing>) {
        let snapshot = self.scene.snapshot;
        let (mut ids, mut found) = (Vec::new(), Vec::<Standing>::new());
        for (k, level) in self.block.levels.iter().enumerate() {
            for o in spatial::children(snapshot, types::COLUMN, level.id) {
                let at = Column::from_values(&o.values)
                    .filter(|_| !phase::is_demolished(snapshot, o.id))
                    .and_then(|c| Some(c.center(&structural::section(snapshot, c.section)?)));
                let Some(at) = at.map(|p| self.block.frame.local(p)) else {
                    continue;
                };
                match found.iter_mut().find(|s| dist(s.at, at) < 0.3) {
                    Some(s) => s.top = s.top.max(k),
                    None => {
                        ids.push(o.id);
                        found.push(Standing { at, top: k });
                    }
                }
            }
        }
        (ids, found)
    }

    /// The grid lines of the building.
    fn grids(&self) -> Vec<(ObjectId, [P; 2])> {
        spatial::children(self.scene.snapshot, types::GRID, self.block.id)
            .iter()
            .filter_map(|o| {
                let g = Grid::from_values(&o.values)?;
                Some((o.id, [g.start, g.end].map(|p| self.block.frame.local(p))))
            })
            .collect()
    }

    /// Whether the grid lines are those a planner of this crate draws with a building: the outer
    /// ones 0.25 m inside the walls, and all of them equally far beyond the building.
    fn planned(there: &[(ObjectId, [P; 2])], low: P, high: P) -> bool {
        let same = |a: f64, b: f64| (a - b).abs() < 0.002;
        let mut past = Vec::new();
        for a in 0..2 {
            let o = 1 - a;
            let lines = || there.iter().map(|g| g.1).filter(|[p, q]| same(p[a], q[a]));
            let first = lines().map(|l| l[0][a]).fold(f64::MAX, f64::min);
            let last = lines().map(|l| l[0][a]).fold(f64::MIN, f64::max);
            if !same(first, low[a] + 0.25) || !same(last, high[a] - 0.25) {
                return false;
            }
            past.extend(
                lines().flat_map(|[p, q]| [low[o] - p[o].min(q[o]), p[o].max(q[o]) - high[o]]),
            );
        }
        past.len() == there.len() * 2 && past.iter().all(|p| same(*p, past[0]))
    }

    /// Draws the axes. Those of a planner, on which no column stands yet, make way for them, and
    /// those a person drew stay; an axis ends at its last column where the building goes on.
    fn axes(&mut self, axes: &[Vec<Axis>; 2], standing: bool) {
        let Some(ground) = self.block.levels.first() else {
            return;
        };
        let (low, high) = ground.bounds();
        let there = self.grids();
        let keep = !there.is_empty() && (standing || !Self::planned(&there, low, high));
        let mut far = [low.map(|v| v - PAST), high.map(|v| v + PAST)];
        if !there.is_empty() {
            let ends = || there.iter().flat_map(|g| g.1);
            for a in 0..2 {
                far[0][a] = ends().map(|p| p[a]).fold(low[a] - 1.0, f64::min);
                far[1][a] = ends().map(|p| p[a]).fold(high[a] + 1.0, f64::max);
            }
        }
        if !keep && !there.is_empty() {
            let old = there.iter().map(|g| g.0).collect();
            let step = Step::new("archbuilder.object.delete", json!({}));
            self.out.steps.push(step.on(old).optional());
        }
        // Where heads of axes and marks of sections are, for the lines along either direction.
        let snapshot = self.scene.snapshot;
        let mut marks: [Vec<P>; 2] = [Vec::new(), Vec::new()];
        for view in spatial::children(snapshot, types::MODEL_VIEW, self.block.id) {
            let view = ModelView::from_values(&view.values);
            let section = view.filter(|v| v.kind == ViewKind::Section);
            if let Some((p, q)) = section.and_then(|v| v.line) {
                let line = [p, q].map(|p| self.block.frame.local(p));
                marks[usize::from((line[0][1] - line[1][1]).abs() < 0.01)].extend(line);
            }
        }
        let scale = super::drawings::plan_of(snapshot, ground.id)
            .and_then(|v| PlanView::from_values(&spatial::get(snapshot, v)?.values))
            .map_or(100.0, |v| v.scale);
        for (a, list) in axes.iter().enumerate() {
            let o = 1 - a;
            for (i, axis) in list.iter().enumerate() {
                let known = there.iter().any(|(_, [p, q])| {
                    (p[a] - q[a]).abs() < 0.01 && (p[a] - axis.at).abs() < SAME_AXIS
                });
                if keep && known {
                    continue;
                }
                let from = axis.reach.first().map_or(low[o], |r| r.0);
                let to = axis.reach.last().map_or(high[o], |r| r.1);
                let mut heads = [from < low[o] + 1.0, to > high[o] - 1.0];
                if heads == [false, false] {
                    heads = [true, true];
                }
                let mut ends = [[axis.at; 2]; 2];
                ends[0][o] = if heads[0] { far[0][o] } else { from - 0.8 };
                ends[1][o] = if heads[1] { far[1][o] } else { to + 0.8 };
                for (e, end) in ends.iter_mut().enumerate().filter(|(e, _)| heads[*e]) {
                    let near = |p: &P, end: &P| {
                        (p[a] - end[a]).abs() < MARK * scale && (p[o] - end[o]).abs() < HEAD * scale
                    };
                    while marks[a].iter().any(|p| near(p, end)) {
                        end[o] += [-HEAD, HEAD][e] * scale * 1.01;
                    }
                    marks[a].push(*end);
                }
                let label = if a == 0 {
                    (i + 1).to_string()
                } else {
                    letters(i)
                };
                let name = format!("structure.{}.axis.{a}.{i}", self.index);
                let mut params = json!({
                    "start": self.block.frame.world(ends[0]),
                    "end": self.block.frame.world(ends[1]),
                    "building": self.block.id.to_string(),
                });
                if !keep {
                    params["label"] = json!(label);
                }
                self.out.steps.push(
                    Step::new("archbuilder.grid.create", params)
                        .bind(name.clone(), "grid")
                        .optional(),
                );
                if heads != [true, true] {
                    self.push(
                        "archbuilder.datum.set_extent",
                        json!({
                            "objects": [reference(name)],
                            "head_start": heads[0],
                            "head_end": heads[1],
                        }),
                    );
                }
            }
        }
    }

    /// The first marks of `key` on a storey that are free: the letter, the number of the storey
    /// and that of the member.
    fn marks(&self, key: &str, letter: &str, k: usize) -> impl Iterator<Item = String> + use<> {
        let taken: BTreeSet<String> = self
            .block
            .levels
            .get(k)
            .map(|l| spatial::children(self.scene.snapshot, key, l.id))
            .unwrap_or_default()
            .iter()
            .filter_map(|o| types::text(&o.values, 0).map(str::to_owned))
            .collect();
        let letter = letter.to_owned();
        (1..)
            .map(move |n| format!("{letter}{}{n:02}", k + 1))
            .filter(move |m| !taken.contains(m))
    }

    /// The steps of the new columns; the sizes used, and what the foundations carry.
    fn members(&mut self, frame: &Frame, ids: &[ObjectId]) -> (BTreeSet<String>, Vec<Foot>) {
        let mut sections = BTreeSet::new();
        let storeys = self.block.levels.len();
        let mut new: Vec<&Post> = frame.posts.iter().filter(|p| p.stands.is_none()).collect();
        // Counted from the top left of the drawing, as it is read.
        new.sort_by_key(|p| (std::cmp::Reverse(p.axis[1]), p.axis[0]));
        let mut feet: Vec<Foot> = frame
            .posts
            .iter()
            .filter_map(|p| {
                Some(Foot {
                    at: p.at,
                    refs: json!(ids.get(p.stands?)?.to_string()),
                    top: p.top,
                    area: p.area,
                    stands: true,
                })
            })
            .collect();
        let letter = if self.scene.turkish { "S" } else { "C" };
        for (k, level) in self.block.levels.iter().enumerate() {
            let mut marks = self.marks(types::COLUMN, letter, k);
            for (n, post) in new.iter().enumerate() {
                let mark = marks.next();
                if post.top < k {
                    continue;
                }
                let upper = k >= storeys.div_ceil(2) && storeys > 1;
                let [long, short] = frame.sizes.of(upper, post.inner);
                let section = format!("{:.0}x{:.0}", long * 100.0, short * 100.0);
                let mut params = json!({
                    "storey": level.id.to_string(),
                    "at": self.block.frame.world(post.at),
                    "name": mark,
                    "section": section,
                });
                if !level.roofed {
                    params["height"] = json!(level.height);
                }
                let quarter = if post.along_y {
                    std::f64::consts::FRAC_PI_2
                } else {
                    0.0
                };
                let turn = self.block.frame.turn() + quarter;
                if turn != 0.0 {
                    params["rotation"] = json!(turn);
                }
                let mut step = Step::new("archbuilder.column.create", params).optional();
                if k == 0 {
                    let name = format!("structure.{}.{n}", self.index);
                    step = step.bind(name.clone(), "member");
                    feet.push(Foot {
                        at: post.at,
                        refs: reference(name),
                        top: post.top,
                        area: post.area,
                        stands: false,
                    });
                }
                self.out.steps.push(step);
                self.columns += 1;
                sections.insert(section);
            }
        }
        (sections, feet)
    }

    /// Beams along the axes, their depth by their span; the sizes used.
    fn beams_between(&mut self, frame: &Frame, spec: &Spec) -> BTreeSet<String> {
        let mut sections = BTreeSet::new();
        let letter = if self.scene.turkish { "KR" } else { "B" };
        // One section for all long beams, for few sizes in a building.
        let long = |s: &frame::Span| dist(s.from, s.to) > 9.05;
        let mut levels = self.block.levels.iter().enumerate();
        let deepest = if levels.any(|(k, level)| frame.spans(level, k).iter().any(long)) {
            "30x85"
        } else {
            "30x75"
        };
        for (k, level) in self.block.levels.iter().enumerate() {
            // A storey that has beams keeps them as they are.
            if !spatial::children(self.scene.snapshot, types::BEAM, level.id).is_empty() {
                continue;
            }
            let mut marks = self.marks(types::BEAM, letter, k);
            for span in frame.spans(level, k) {
                // A stair or an elevator has walls of its own, and its floor is open.
                if frame::over_void(level, span.from, span.to) {
                    continue;
                }
                let length = dist(span.from, span.to);
                self.longest = self.longest.max(length);
                let limit = span.limit(spec);
                if length > limit + 0.01 {
                    self.finding("long_span", length, limit, k);
                }
                // As deep as a twelfth of the span.
                let section = match length {
                    s if s <= 5.4 => "30x45",
                    s if s <= 7.5 => "30x60",
                    _ => deepest,
                };
                sections.insert(section.to_owned());
                self.beam(level, [span.from, span.to], section, marks.next());
            }
        }
        sections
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

    /// Pads under the columns, or one raft when the building is tall or the pads would meet.
    fn foundations(&mut self, posts: &[Foot], storeys: usize) -> &'static str {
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
        let side = |p: &Foot| {
            #[allow(clippy::cast_precision_loss, reason = "a storey count")]
            let floors = (p.top + 2) as f64;
            up((p.area * load * floors / bearing).sqrt(), 0.1).max(1.0)
        };
        let bare: Vec<&Foot> = posts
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

fn ring(points: &[[f64; 2]]) -> f64 {
    let next = points.iter().cycle().skip(1);
    let twice: f64 = points
        .iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    twice.abs() / 2.0
}

/// The letters of the level axis `i`: A to Z, then AA.
fn letters(i: usize) -> String {
    let letter = u8::try_from(i % 26).map_or('A', |i| char::from(b'A' + i));
    if i < 26 {
        letter.to_string()
    } else {
        format!("{}{letter}", letters(i / 26 - 1))
    }
}

fn up(value: f64, step: f64) -> f64 {
    ((value / step - 1.0e-6).ceil() * step * 100.0).round() / 100.0
}

/// Joins the beams and columns with the bodies they share space with, so that no volume is
/// counted twice and the plan marks no open overlap. A pair that was left apart stays so.
#[must_use]
pub fn joins(snapshot: &Snapshot) -> Vec<Step> {
    let carries = |id| {
        spatial::type_of(snapshot, id).is_some_and(|t| matches!(&*t, types::BEAM | types::COLUMN))
    };
    bodies::overlaps(snapshot)
        .iter()
        .filter(|o| carries(o.first) || carries(o.second))
        .map(|o| {
            Step::new(
                "archbuilder.body.join",
                json!({"first": o.first.to_string(), "second": o.second.to_string()}),
            )
            .optional()
        })
        .collect()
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
