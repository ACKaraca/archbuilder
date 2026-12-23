//! The outline of a building longer or shorter on one side.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::annotation::{Anchor, Annotation};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::floor::{self, Face, Floor};
use archbuilder_model::foundation::{Foundation, FoundationKind};
use archbuilder_model::railing::Railing;
use archbuilder_model::roof::Roof;
use archbuilder_model::{ramp, run, spatial, stair, structural, types};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::furnish::footprint;
use super::layout::{Layout, P, Side, bounds, dot, length, local, plus, sub, unit, world};
use super::roof::footprints;
use super::slide::{ONE_LINE, Run, column_outline, runs};
use super::{id_of, orphans, outbuilding, plot, round};
use crate::agent::Answer;
use crate::agent::query::stored_fields;
use crate::agent::tools::{Toolbox, read, tool};
use crate::complete::site::{self, Rect};
use crate::provider::Tool;

/// How far a building may grow or shrink in one step.
const MOST: f64 = 50.0;
/// Coordinates this close are the same.
const SAME: f64 = 1e-4;
/// What stands this close to the facade inside belongs to it.
const BESIDE: f64 = 0.2;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExtendBuilding {
    /// The side that moves: `north`, `south`, `east` or `west`.
    side: Side,
    /// How far it moves outward, in meters; negative makes the building shorter.
    distance: f64,
    /// The building, by name or identifier, when there are several.
    #[serde(default)]
    building: Option<String>,
}

pub(super) fn tools() -> Vec<Tool> {
    vec![tool::<ExtendBuilding>(
        "extend_building",
        "Makes a building longer or shorter on one side: the facade that is farthest out there \
         moves on every storey, and floors, roof, balconies and grids follow. The rooms at that \
         side get larger or smaller; `split_room` or `resize_room` share the space out \
         afterwards. Only when the person asks for a larger or smaller building, or agrees to it: \
         a room that is to be larger gets its space inside first, with `resize_room`.",
    )]
}

/// The facade that moves on one storey.
struct Front {
    layout: Layout,
    /// The region and its side, for each room at the facade.
    sides: Vec<(usize, Run)>,
    walls: Vec<ObjectId>,
}

/// The points of an element in plan before the edit, with what moves them.
enum Shape {
    /// The outline, loop by loop; the edges of a roof have the number of their point.
    Outline(Vec<P>),
    /// The points of a path.
    Path(Vec<P>),
    /// The two ends of a beam.
    Beam(Vec<P>),
    /// The points of a pipe, a duct or a cable, with their heights.
    Run(Vec<[f64; 3]>),
    /// The boundary of a raft.
    Raft(Vec<P>),
    /// Something that keeps its shape.
    Block(Vec<P>),
}

fn face_name(face: Face) -> &'static str {
    match face {
        Face::Interior => "interior",
        Face::Exterior => "exterior",
        Face::Center => "center",
        Face::CoreInterior => "core_interior",
        Face::CoreExterior => "core_exterior",
    }
}

/// The paving that is left when the facade at `line` moves out by `by`, and what of
/// it is new: a way along the facade goes along beside it and stays joined to the rest.
fn pave_around(
    rects: &[Rect],
    (n, line, by, [low, high]): (P, f64, f64, P),
    plot: Option<Rect>,
) -> (Vec<Rect>, Vec<Rect>) {
    /// The width of a way, the least one that is worth it, and how far paving may keep off.
    const WAY: f64 = 1.6;
    const LEAST: f64 = 0.8;
    const OFF: f64 = 0.3;
    let turned = |r: &Rect| Rect::of(r.corners().map(|p| local(p, n)));
    let back = |r: Rect| Rect::of(r.corners().map(|p| world(p, n)));
    let there: Vec<Rect> = rects.iter().filter_map(turned).collect();
    let before = |r: &&Rect| r.x1 > line + 1e-6 && r.y1 > low + 1e-6 && r.y0 < high - 1e-6;
    let off = there.iter().filter(before).map(|r| r.x0 - line);
    let off = off.fold(OFF, f64::min).max(0.0);
    let cut = Rect {
        x0: line,
        x1: line + by + off,
        y0: low,
        y1: high,
    };
    let rest: Vec<Rect> = there.iter().flat_map(|r| r.without(cut)).collect();
    if rest == there {
        return (rects.to_vec(), Vec::new());
    }
    let plot = plot.as_ref().and_then(turned);
    let mut new = Vec::new();
    for r in there.iter().filter(before) {
        if r.x1 > cut.x1 + LEAST {
            continue;
        }
        let (from, to) = (r.x0.max(line), r.x1 + by);
        new.push(Rect {
            x0: from + by,
            x1: to,
            y0: r.y0.max(low),
            y1: r.y1.min(high),
        });
        // Round the corner to what lies beside the house.
        for (end, past, y0, y1) in [
            (low, low - 0.01, low - WAY, low),
            (high, high + 0.01, high, high + WAY),
        ] {
            let goes_on = there
                .iter()
                .any(|q| q.x0 < r.x1 && q.x1 > from && q.y0 < past && q.y1 > past);
            if goes_on && r.y0 < end + 1e-3 && r.y1 > end - 1e-3 {
                new.push(Rect {
                    x0: from,
                    x1: to,
                    y0,
                    y1,
                });
            }
        }
    }
    if let Some(plot) = plot {
        for r in &mut new {
            r.x1 = r.x1.min(plot.x1);
            r.y0 = r.y0.max(plot.y0);
            r.y1 = r.y1.min(plot.y1);
        }
    }
    new.retain(|r| r.width() > LEAST && r.depth() > 0.0);
    let new: Vec<Rect> = new.into_iter().filter_map(back).collect();
    let mut all: Vec<Rect> = rest.into_iter().filter_map(back).collect();
    all.extend(&new);
    (all, new)
}

/// The outline of a floor, a ceiling or a shaft as it is now.
fn boundary(snapshot: &Snapshot, id: ObjectId) -> Option<(Floor, Vec<P>)> {
    let object = spatial::get(snapshot, id)?;
    let slots = floor::slots_of(&spatial::type_of(snapshot, id)?)?;
    let floor = Floor::read(&object.values, slots)?;
    let points = floor.boundary_in(snapshot)?.loops.concat();
    (points.len() == floor.vertices.len()).then_some((floor, points))
}

fn shape(snapshot: &Snapshot, id: ObjectId) -> Option<Shape> {
    let object = spatial::get(snapshot, id)?;
    let values = &object.values;
    Some(match spatial::type_of(snapshot, id)?.as_str() {
        types::FLOOR | types::CEILING => Shape::Outline(boundary(snapshot, id)?.1),
        types::ROOF => Shape::Outline(Roof::from_values(values)?.footprint_in(snapshot)?),
        types::RAILING => {
            let railing = Railing::from_values(values).filter(|r| r.host.is_none())?;
            Shape::Path(
                railing
                    .path
                    .iter()
                    .map(|v| [v.point[0], v.point[1]])
                    .collect(),
            )
        }
        types::COLUMN => Shape::Block(column_outline(snapshot, &object)?),
        types::BEAM => {
            let beam = structural::Beam::from_values(values)?;
            Shape::Beam(vec![beam.start, beam.end])
        }
        types::RUN => Shape::Run(run::Run::from_values(values)?.path),
        types::FOUNDATION => {
            let raft = Foundation::from_values(values)
                .filter(|f| f.kind == FoundationKind::Raft && !f.path.is_empty())?;
            Shape::Raft(raft.path)
        }
        types::COMPONENT => Shape::Block(footprint(snapshot, &Component::of(&object)?)),
        types::STAIR => Shape::Block(stair::Placed::of(snapshot, &object)?.outline()),
        types::RAMP => Shape::Block(ramp::Placed::of(snapshot, &object)?.outline()),
        _ => return None,
    })
}

impl Toolbox<'_> {
    pub(super) fn extend_building(&mut self, input: &Value) -> Answer {
        let ask: ExtendBuilding = read(input)?;
        if !ask.distance.is_finite() || !(0.05..=MOST).contains(&ask.distance.abs()) {
            return Err(format!("give a distance between 0.05 and {MOST} m"));
        }
        let building = self.building(ask.building.as_deref())?;
        self.edit(|t| t.move_front(building, ask.side, ask.distance))
    }

    fn move_front(
        &mut self,
        building: ObjectId,
        side: Side,
        by: f64,
    ) -> Result<Map<String, Value>, String> {
        let stack = self.stack(building);
        let area = |t: &Self| -> f64 {
            stack
                .iter()
                .filter(|f| f.rooms)
                // A court runs the other way round and counts against.
                .flat_map(|f| footprints(t, f.id).into_iter().chain(t.courts(f.id)))
                .map(|l| floor::signed_area(&l))
                .sum()
        };
        let before = area(self);
        let storeys: Vec<ObjectId> = stack.iter().map(|f| f.id).collect();
        let (fronts, n, line, thick) = self.fronts(&storeys, side)?;
        let near_boundary = self.keep_to_plot(building, side, (n, by))?;
        let cut = line - thick - 0.02;
        let far = |p: P| dot(p, n) > cut;
        let step = [n[0] * by, n[1] * by];
        let start = self.workspace.snapshot();

        let [beside, mut along, ways] = self.carried(building, (side, cut, by))?;
        let (garden, cleared) = self.garden(&storeys, (n, line, by), &beside, &ways)?;
        // What stands wholly beyond the inner face of the facade goes along.
        let shapes: BTreeMap<ObjectId, Shape> = storeys
            .iter()
            .flat_map(|s| self.elements(*s, |_| true))
            .filter(|id| !beside.contains(id) && !garden.contains(id))
            .filter_map(|id| Some((id, shape(&start, id)?)))
            .collect();
        let near = |p: P| dot(p, n) > cut - BESIDE;
        let is = |id: &ObjectId, key: &str| spatial::type_of(&start, *id).as_deref() == Some(key);
        let whole: Vec<ObjectId> = shapes
            .iter()
            .filter(|(id, s)| match s {
                Shape::Outline(p) | Shape::Path(p) => p.iter().all(|p| far(*p)),
                Shape::Beam(p) => p.iter().all(|p| near(*p)),
                Shape::Run(p) => p.iter().all(|[x, y, _]| near([*x, *y])),
                Shape::Raft(_) => false,
                // A column in the facade or right behind it.
                Shape::Block(p) if is(id, types::COLUMN) => p.iter().any(|p| near(*p)),
                Shape::Block(p) => p.iter().all(|p| near(*p)),
            } && !is(id, types::ROOF))
            .map(|(id, _)| *id)
            .collect();
        if !whole.is_empty() {
            self.shift(&whole, step)?;
        }

        let mut notes: Vec<String> = near_boundary.into_iter().chain(cleared).collect();
        for front in &fronts {
            let storey = front.layout.storey;
            let contents = self.contents(storey);
            let mut homeless = Vec::new();
            for (at, run) in &front.sides {
                self.may_slide(&front.layout, *at, run, by, Some(&whole))
                    .map_err(|why| self.in_stairwell(&storeys, why))?;
                if by < 0.0 {
                    let (moved, doors) = self.carry_openings(&front.layout, run, by)?;
                    homeless.extend(doors);
                    for note in moved {
                        if !notes.contains(&note) {
                            notes.push(note);
                        }
                    }
                }
            }
            // What is built onto the facade moves in one step with it, for their walls are joined.
            let mut moving = front.walls.clone();
            moving.append(&mut along);
            self.shift(&moving, step)?;
            for (at, run) in &front.sides {
                self.seat_rooms(&front.layout, *at, run, by)?;
            }
            notes.extend(self.rehang(storey, homeless)?);
            notes.extend(self.refit(storey, &contents)?);
        }

        let rest = shapes.iter().filter(|(id, _)| !whole.contains(id));
        notes.extend(self.follow(rest, (n, cut, by))?);
        self.move_lines(building, (n, cut), by)?;

        let after = area(self);
        let mut answer = Map::new();
        answer.insert(
            "done".into(),
            json!(format!(
                "the {} side moved {} m {}",
                side.name(),
                round(by.abs()),
                if by > 0.0 { "out" } else { "in" }
            )),
        );
        answer.insert("gross_area_before".into(), json!(round(before)));
        answer.insert("gross_area_after".into(), json!(round(after)));
        if !notes.is_empty() {
            answer.insert("also".into(), json!(notes));
        }
        Ok(answer)
    }

    /// What stands on the ground around the house and stays there when a facade moves: paving,
    /// which starts at the facade again, parking spaces and plants, which are gone where the
    /// building comes. Says how many.
    fn garden(
        &mut self,
        storeys: &[ObjectId],
        (n, line, by): (P, f64, f64),
        beside: &[ObjectId],
        ways: &[ObjectId],
    ) -> Result<(BTreeSet<ObjectId>, Option<String>), String> {
        let snapshot = self.workspace.snapshot();
        let mut out = BTreeSet::new();
        if spatial::objects(&snapshot, types::PROPERTY_LINE).is_empty() {
            return Ok((out, None));
        }
        let house: Vec<P> = storeys
            .iter()
            .flat_map(|s| footprints(self, *s).concat())
            .collect();
        let (low, high) = bounds(&house.iter().map(|p| local(*p, n)).collect::<Vec<_>>());
        let middle = [0, 1].map(|i| f64::midpoint(low[i], high[i]));
        let plot = plot::around(&snapshot, world(middle, n)).and_then(Rect::of);
        // In front of the facade, and how near to it.
        let gap = |points: &[P]| -> Option<f64> {
            let (from, to) = bounds(&points.iter().map(|p| local(*p, n)).collect::<Vec<_>>());
            (from[1] < high[1] && to[1] > low[1] && to[0] > line).then_some(from[0] - line)
        };
        let (mut gone, mut bays) = (Vec::new(), Vec::new());
        let (mut laid, mut plants) = (Vec::new(), Vec::new());
        let all: Vec<ObjectId> = storeys
            .iter()
            .flat_map(|s| self.elements(*s, |k| k == types::FLOOR || k == types::COMPONENT))
            .collect();
        for id in all {
            let Some(object) = spatial::get(&snapshot, id) else {
                continue;
            };
            if let Some(piece) = Component::of(&object) {
                let there = gap(&footprint(&snapshot, &piece));
                match site::family_key(&snapshot, &piece) {
                    Some("tree_broadleaf" | "tree_conifer" | "shrub") => {
                        out.insert(id);
                        if there.is_some_and(|g| by > g) {
                            gone.push(id);
                        } else {
                            plants.extend(Rect::of(footprint(&snapshot, &piece)).map(|r| (id, r)));
                        }
                    }
                    Some("parking_bay" | "parking_bay_accessible") => {
                        out.insert(id);
                        if there.is_some_and(|g| by > g) {
                            gone.push(id);
                            bays.extend(Rect::of(footprint(&snapshot, &piece)));
                        }
                    }
                    _ => {}
                }
            } else if site::is_paving(&snapshot, &object)
                && (!beside.contains(&id) || ways.contains(&id))
            {
                out.insert(id);
                let way = ways.contains(&id);
                let rects = outbuilding::plain_paving(&snapshot, id);
                match rects.filter(|_| by > 0.0 && !way && n[0].abs().min(n[1].abs()) < 1e-6) {
                    Some(rects) => {
                        let beside = (n, line, by, [low[1], high[1]]);
                        let (rest, new) = pave_around(&rects, beside, plot);
                        if rest != rects {
                            let on = object.header.owner.unwrap_or(storeys[0]);
                            self.lay_paving(on, id, &rest)?;
                        }
                        laid.extend(new);
                    }
                    None => self.pave_again(id, (n, line, by), way, gap)?,
                }
            }
        }
        let on_it = |r: &Rect| laid.iter().any(|l: &Rect| l.overlaps(*r));
        gone.extend(plants.iter().filter(|(_, r)| on_it(r)).map(|(id, _)| *id));
        let count = gone.len() - bays.len();
        out.retain(|id| !gone.contains(id));
        self.erase(gone)?;
        let now = self.workspace.snapshot();
        for id in &out {
            if let Some(rects) = outbuilding::plain_paving(&now, *id)
                && let Some(storey) = spatial::get(&now, *id).and_then(|f| f.header.owner)
            {
                self.cut_paving(storey, *id, &rects, &bays)?;
            }
        }
        Ok((
            out,
            (count > 0).then(|| format!("{count} trees and shrubs were in the way and are gone")),
        ))
    }

    /// Paving starts at the facade again after that moved: what was at it, or is under the
    /// building now, is put before it. A way from an outbuilding starts where that ends.
    fn pave_again(
        &mut self,
        id: ObjectId,
        (n, line, by): (P, f64, f64),
        way: bool,
        gap: impl Fn(&[P]) -> Option<f64>,
    ) -> Result<(), String> {
        /// How far from the facade a path to a door may start.
        const AT: f64 = 1.0;
        let snapshot = self.workspace.snapshot();
        let Some((floor, points)) = boundary(&snapshot, id) else {
            return Ok(());
        };
        let start = points.iter().map(|p| dot(*p, n)).fold(f64::MAX, f64::min);
        let Some(free) = (if way {
            Some(start - line)
        } else {
            gap(&points)
        }) else {
            return Ok(());
        };
        // Paving beside the house as well as before it keeps its part there.
        let from = if free < 0.0 { 0.3 } else { free.min(0.3) };
        let to = if way { start + by } else { line + by + from };
        let moved = |p: P| {
            let at = dot(p, n);
            let first = at < start + 0.01 && (way || (0.0..AT).contains(&free));
            let under = at > line - 0.05 && at < to;
            if first || under {
                plus(p, n, to - at)
            } else {
                p
            }
        };
        if points.iter().all(|p| *p == moved(*p)) {
            return Ok(());
        }
        let mut vertices: Vec<(u32, P)> = Vec::new();
        for (v, p) in floor.vertices.iter().zip(&points) {
            let p = moved(*p);
            let same = |q: &(u32, P)| q.0 == v.loop_index && length(sub(q.1, p)) < 1e-3;
            let first = vertices.iter().find(|q| q.0 == v.loop_index).copied();
            let last = floor
                .vertices
                .iter()
                .rev()
                .find(|w| w.loop_index == v.loop_index);
            let closes =
                last.is_some_and(|w| std::ptr::eq(w, v)) && first.is_some_and(|q| same(&q));
            if !vertices.last().is_some_and(same) && !closes {
                vertices.push((v.loop_index, p));
            }
        }
        let main: Vec<P> = vertices.iter().filter(|v| v.0 == 0).map(|v| v.1).collect();
        if main.len() < 3 || floor::signed_area(&main).abs() < 0.05 {
            return self.erase(vec![id]);
        }
        let vertices: Vec<Value> = vertices
            .iter()
            .map(|(k, p)| json!({ "loop_index": k, "point": p, "bulge": 0.0 }))
            .collect();
        self.act(
            "archbuilder.floor.edit_boundary",
            json!({ "floor": id.to_string(), "vertices": vertices }),
        )
        .map(|_| ())
    }

    /// Says what helps when it is a stair or an elevator that is in the way.
    fn in_stairwell(&self, storeys: &[ObjectId], why: String) -> String {
        storeys
            .iter()
            .flat_map(|s| self.elements(*s, |k| k == types::STAIR || k == types::ELEVATOR))
            .map(|id| self.name_of(id))
            .find(|name| why.contains(name.as_str()))
            .map_or(why, |name| {
                format!(
                    "the room of {name} would be too small for it; `edit_stairs` can put it \
                     elsewhere first"
                )
            })
    }

    /// The ends and corners at a facade that moved go along with it. Says what could not.
    fn follow<'a>(
        &mut self,
        shapes: impl Iterator<Item = (&'a ObjectId, &'a Shape)>,
        (n, cut, by): (P, f64, f64),
    ) -> Result<Option<String>, String> {
        let far = |p: P| dot(p, n) > cut;
        let near = |p: P| dot(p, n) > cut - BESIDE;
        let mut stiff = 0;
        for (id, shape) in shapes {
            match shape {
                Shape::Outline(old) => self.stretch(*id, old, (n, cut, by))?,
                Shape::Path(old) => {
                    for (k, p) in old.iter().enumerate().filter(|(_, p)| far(**p)) {
                        self.act(
                            "archbuilder.railing.move_point",
                            json!({ "railing": id.to_string(), "vertex": k, "to": plus(*p, n, by) }),
                        )?;
                    }
                }
                Shape::Beam(old) => {
                    for (end, p) in ["start", "end"].iter().zip(old).filter(|(_, p)| near(**p)) {
                        for (axis, value) in ["x", "y"].iter().zip(plus(*p, n, by)) {
                            self.set(&[*id], &format!("{end}_{axis}"), json!(value))?;
                        }
                    }
                }
                Shape::Run(old) => {
                    // What the facade passes over stops behind it.
                    let last = cut - BESIDE + by;
                    let to: Vec<[f64; 3]> = old
                        .iter()
                        .map(|&[x, y, z]| {
                            let at = dot([x, y], n);
                            let step = if near([x, y]) {
                                by
                            } else {
                                (last - at).min(0.0)
                            };
                            let [x, y] = plus([x, y], n, step);
                            [x, y, z]
                        })
                        .collect();
                    if self.attempt(|t| t.bend(*id, old, &to, (n, by))).is_err()
                        && self.attempt(|t| t.lay_run(*id, &to)).is_err()
                    {
                        stiff += 1;
                    }
                }
                Shape::Raft(old) => {
                    let points: Vec<P> = old
                        .iter()
                        .map(|p| if far(*p) { plus(*p, n, by) } else { *p })
                        .collect();
                    self.lay_raft(*id, &points)?;
                }
                Shape::Block(_) => {}
            }
        }
        Ok((stiff > 0).then(|| format!("{stiff} pipes or ducts could not follow the facade")))
    }

    /// The facade on a side of the storeys that is farthest out: its walls on every storey, the
    /// direction it looks to, how far out it is, and its thickness.
    fn fronts(
        &self,
        storeys: &[ObjectId],
        side: Side,
    ) -> Result<(Vec<Front>, P, f64, f64), String> {
        let layouts: Vec<Layout> = storeys.iter().map(|s| self.layout(*s)).collect();
        // The free sides that look there: storey, region, run, direction, how far out.
        let mut free: Vec<(usize, usize, Run, P, f64)> = Vec::new();
        let mut thick: f64 = 0.0;
        for (s, layout) in layouts.iter().enumerate() {
            for (at, region) in layout.regions.iter().enumerate() {
                for run in runs(region) {
                    let Some(edge) = run.edges.first() else {
                        continue;
                    };
                    let n = edge.outward();
                    let outer = run
                        .edges
                        .iter()
                        .any(|e| layout.across(at, e).iter().any(|a| a.region.is_none()));
                    if !outer || Side::of(n) != side {
                        continue;
                    }
                    let out = run
                        .edges
                        .iter()
                        .filter_map(|e| Some(dot(e.a, n) + layout.wall(e.wall)?.thickness))
                        .fold(f64::MIN, f64::max);
                    free.push((s, at, run, n, out));
                }
            }
        }
        let n = free
            .iter()
            .max_by(|a, b| a.2.length().total_cmp(&b.2.length()))
            .map(|f| f.3)
            .ok_or_else(|| format!("the building has no straight facade to the {}", side.name()))?;
        if free.iter().any(|f| dot(f.3, n) < 0.9999) {
            return Err(format!(
                "the facade to the {} has parts at an angle to each other, so it cannot move as one",
                side.name()
            ));
        }
        let line = free.iter().map(|f| f.4).fold(f64::MIN, f64::max);
        free.retain(|f| f.4 > line - ONE_LINE);
        let mut out: Vec<Front> = Vec::new();
        for (s, layout) in layouts.into_iter().enumerate() {
            let sides: Vec<(usize, Run)> = free
                .iter()
                .filter(|f| f.0 == s)
                .map(|f| (f.1, f.2.clone()))
                .collect();
            if sides.is_empty() {
                continue;
            }
            let walls: BTreeSet<ObjectId> = sides
                .iter()
                .flat_map(|(_, r)| r.edges.iter().map(|e| e.wall))
                .collect();
            thick = walls
                .iter()
                .filter_map(|w| layout.wall(*w))
                .map(|w| w.thickness)
                .fold(thick, f64::max);
            out.push(Front {
                layout,
                sides,
                walls: walls.into_iter().collect(),
            });
        }
        Ok((out, n, line, thick))
    }

    /// A raft with another boundary: no command changes that of one that is there.
    fn lay_raft(&mut self, id: ObjectId, points: &[P]) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let object = spatial::get(&snapshot, id).ok_or("the wall is gone")?;
        let (Some(raft), Some(storey)) =
            (Foundation::from_values(&object.values), object.header.owner)
        else {
            return Ok(());
        };
        let name = self.name_of(id);
        self.erase(vec![id])?;
        let made = self.act(
            "archbuilder.raft.create",
            json!({
                "points": points, "storey": storey.to_string(),
                "thickness": raft.thickness, "top_offset": raft.top_offset,
            }),
        )?;
        let made = json!({ "raft": made["members"][0] });
        let made = id_of(&made, "raft")?;
        self.set(&[made], "name", json!(name))
    }

    /// Moves the points of a run, the one ahead first: two of them never fall together.
    fn bend(
        &mut self,
        id: ObjectId,
        old: &[[f64; 3]],
        to: &[[f64; 3]],
        (n, by): (P, f64),
    ) -> Result<(), String> {
        let ahead = |k: &usize| dot([old[*k][0], old[*k][1]], n) * by.signum();
        let mut order: Vec<usize> = (0..old.len()).filter(|k| old[*k] != to[*k]).collect();
        order.sort_by(|a, b| ahead(b).total_cmp(&ahead(a)));
        for k in order {
            self.act(
                "archbuilder.run.move_point",
                json!({ "run": id.to_string(), "index": k, "to": to[k] }),
            )?;
        }
        Ok(())
    }

    /// A run laid again without the points that fall together; nothing where only one is left.
    pub(super) fn lay_run(&mut self, id: ObjectId, to: &[[f64; 3]]) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let object = spatial::get(&snapshot, id).ok_or("the wall is gone")?;
        let old = run::Run::from_values(&object.values).ok_or("the wall is gone")?;
        let mut points = to.to_vec();
        points.dedup_by(|a, b| {
            let gap = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
            gap.iter().map(|d| d * d).sum::<f64>().sqrt() < run::MIN_SEGMENT
        });
        let name = self.name_of(id);
        self.erase(vec![id])?;
        if points.len() < 2 {
            return Ok(());
        }
        let mut params = json!({
            "storey": object.header.owner.map(|s| s.to_string()), "points": points,
            "shape": old.shape.name(), "insulation": old.insulation, "lining": old.lining,
            "system": old.system.map(|s| s.to_string()),
            "run_type": old.run_type.map(|t| t.to_string()),
            "hanger_spacing": old.hanger_spacing, "name": name,
        });
        if old.shape == run::Shape::Round {
            params["diameter"] = json!(old.diameter);
        } else {
            params["width"] = json!(old.width);
            params["height"] = json!(old.height);
        }
        self.act(&format!("archbuilder.{}.create", old.domain.name()), params)
            .map(|_| ())
    }

    /// Moves the points of an outline that are beyond the line `cut` and did not follow a wall.
    fn stretch(
        &mut self,
        id: ObjectId,
        old: &[P],
        (n, cut, by): (P, f64, f64),
    ) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let stays = |k: usize, now: P| {
            old.get(k).is_some_and(|p| {
                dot(*p, n) > cut && (dot(now, n) - dot(*p, n)).abs() < by.abs() / 2.0
            })
        };
        if let Some((floor, now)) = boundary(&snapshot, id) {
            if !now.iter().enumerate().any(|(k, p)| stays(k, *p)) {
                return Ok(());
            }
            let vertices: Vec<Value> = floor
                .vertices
                .iter()
                .zip(&now)
                .enumerate()
                .map(|(k, (v, p))| {
                    let mut out = json!({
                        "loop_index": v.loop_index,
                        "point": if stays(k, *p) { plus(*p, n, by) } else { *p },
                        "bulge": v.bulge,
                    });
                    if let Some(edge) = &v.edge {
                        out["wall"] = json!(edge.wall.to_string());
                        out["face"] = json!(face_name(edge.face));
                        out["offset"] = json!(edge.offset);
                    }
                    out
                })
                .collect();
            return self
                .act(
                    "archbuilder.floor.edit_boundary",
                    json!({ "floor": id.to_string(), "vertices": vertices }),
                )
                .map(|_| ());
        }
        // A roof: whole edges first, then the corners that are left.
        let points = |t: &Self| -> Option<Vec<P>> {
            let snapshot = t.workspace.snapshot();
            Roof::from_values(&spatial::get(&snapshot, id)?.values)?.footprint_in(&snapshot)
        };
        for k in 0..old.len() {
            let now = points(self).ok_or("the roof has no outline")?;
            let next = (k + 1) % old.len();
            let level = (dot(old[k], n) - dot(old[next], n)).abs() < SAME;
            if now.len() == old.len() && level && stays(k, now[k]) && stays(next, now[next]) {
                self.act(
                    "archbuilder.roof.move_edge",
                    json!({ "roof": id.to_string(), "edge": k, "distance": by }),
                )?;
            }
        }
        for k in 0..old.len() {
            let now = points(self).ok_or("the roof has no outline")?;
            if now.len() == old.len() && stays(k, now[k]) {
                self.act(
                    "archbuilder.roof.move_vertex",
                    json!({ "roof": id.to_string(), "vertex": k, "to": plus(now[k], n, by) }),
                )?;
            }
        }
        Ok(())
    }

    /// Grids, section lines and elevation marks: the ends that are at the facade or beyond it move
    /// with it, and views across the building see as far as before.
    pub(super) fn move_lines(
        &mut self,
        building: ObjectId,
        (n, cut): (P, f64),
        by: f64,
    ) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        for (kind, command) in [
            (types::GRID, "archbuilder.property.set"),
            (types::MODEL_VIEW, "archbuilder.view.set"),
        ] {
            for object in spatial::children(&snapshot, kind, building) {
                let fields = stored_fields(&snapshot, &object);
                let number = |k: &str| fields.get(k).and_then(Value::as_f64);
                if number("bulge").is_some_and(|b| b != 0.0) || fields.get("path").is_some() {
                    continue;
                }
                let mut set: Vec<(String, f64)> = Vec::new();
                let mut ends = Vec::new();
                for end in ["start", "end"] {
                    let names = ["x", "y"].map(|a| format!("{end}_{a}"));
                    let (Some(x), Some(y)) = (number(&names[0]), number(&names[1])) else {
                        break;
                    };
                    ends.push([x, y]);
                    if dot([x, y], n) > cut - ONE_LINE {
                        let to = plus([x, y], n, by);
                        set.extend(names.into_iter().zip(to));
                    }
                }
                let [a, b] = ends[..] else { continue };
                let along = unit(sub(b, a)).map_or(1.0, |d| dot(d, n).abs());
                if let Some(depth) = number("depth").filter(|_| by > 0.0 && along < 0.01) {
                    set.push(("depth".to_owned(), depth + by));
                }
                for (field, value) in set {
                    if number(&field).is_some_and(|old| (old - value).abs() < SAME) {
                        continue;
                    }
                    let id = object.id.to_string();
                    let mut params = json!({ "field": field, "value": value });
                    if kind == types::GRID {
                        params["objects"] = json!([id]);
                    } else {
                        params["view"] = json!(id);
                    }
                    self.act(command, params)?;
                }
                if kind == types::MODEL_VIEW {
                    self.move_marks(&snapshot, object.id, [a, b], (n, cut, by))?;
                }
            }
        }
        Ok(())
    }

    /// The heights beside a section or elevation that ran from `a` to `b` stay beside it: their
    /// places count from its start.
    fn move_marks(
        &mut self,
        before: &Snapshot,
        view: ObjectId,
        [a, b]: [P; 2],
        (n, cut, by): (P, f64, f64),
    ) -> Result<(), String> {
        let Some(d) = unit(sub(b, a)) else {
            return Ok(());
        };
        let to = |p: P| {
            if dot(p, n) > cut { plus(p, n, by) } else { p }
        };
        for object in spatial::children(before, types::ANNOTATION, view) {
            let Some(annotation) = Annotation::from_values(&object.values) else {
                continue;
            };
            for (index, old) in annotation.anchors.iter().enumerate() {
                let x = dot(sub(to(plus(a, d, old.at[0])), to(a)), d);
                if (x - old.at[0]).abs() < SAME {
                    continue;
                }
                let at = [x, old.at[1]];
                if let Some(anchor) = orphans::anchor(&Anchor { at, ..*old }) {
                    self.act(
                        "archbuilder.annotation.reattach",
                        json!({
                            "annotation": object.id.to_string(), "index": index, "anchor": anchor,
                        }),
                    )?;
                }
            }
        }
        Ok(())
    }
}
