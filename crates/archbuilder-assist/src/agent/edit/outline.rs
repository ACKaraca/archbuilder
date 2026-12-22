//! The outline of a building longer or shorter on one side.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::family::loaded::Component;
use archbuilder_model::floor::{self, Face, Floor};
use archbuilder_model::railing::Railing;
use archbuilder_model::roof::Roof;
use archbuilder_model::{ramp, spatial, stair, structural, types};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::furnish::footprint;
use super::layout::{Layout, P, Side, dot, plus, sub, unit};
use super::roof::footprints;
use super::round;
use super::slide::{ONE_LINE, Run, runs};
use crate::agent::Answer;
use crate::agent::query::stored_fields;
use crate::agent::tools::{Toolbox, read, tool};
use crate::provider::Tool;

/// How far a building may grow or shrink in one step.
const MOST: f64 = 50.0;
/// Coordinates this close are the same.
const SAME: f64 = 1e-4;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExtendBuilding {
    /// The side that moves.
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
         afterwards.",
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
        types::COLUMN => Shape::Block(vec![structural::Column::from_values(values)?.at]),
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
                .flat_map(|f| footprints(t, f.id))
                .map(|l| floor::signed_area(&l))
                .sum()
        };
        let before = area(self);
        let storeys: Vec<ObjectId> = stack.iter().map(|f| f.id).collect();
        let (fronts, n, line, thick) = self.fronts(&storeys, side)?;
        let cut = line - thick - 0.02;
        let far = |p: P| dot(p, n) > cut;
        let step = [n[0] * by, n[1] * by];
        let start = self.workspace.snapshot();

        // What stands wholly beyond the inner face of the facade goes along.
        let shapes: BTreeMap<ObjectId, Shape> = storeys
            .iter()
            .flat_map(|s| self.elements(*s, |_| true))
            .filter_map(|id| Some((id, shape(&start, id)?)))
            .collect();
        let whole: Vec<ObjectId> = shapes
            .iter()
            .filter(|(id, s)| match s {
                Shape::Outline(p) | Shape::Path(p) => p.iter().all(|p| far(*p)),
                // A column stands in the facade with its middle inside.
                Shape::Block(p) => p.iter().all(|p| dot(*p, n) > cut - 0.2),
            } && spatial::type_of(&start, **id).as_deref() != Some(types::ROOF))
            .map(|(id, _)| *id)
            .collect();
        if !whole.is_empty() {
            self.shift(&whole, step)?;
        }

        let mut notes: Vec<String> = Vec::new();
        for front in &fronts {
            let storey = front.layout.storey;
            let contents = self.contents(storey);
            let mut homeless = Vec::new();
            for (at, run) in &front.sides {
                self.may_slide(&front.layout, *at, run, by, true)?;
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
            self.shift(&front.walls, step)?;
            for (at, run) in &front.sides {
                self.seat_rooms(&front.layout, *at, run, by)?;
            }
            notes.extend(self.rehang(storey, homeless)?);
            notes.extend(self.refit(storey, &contents)?);
        }

        for (id, shape) in &shapes {
            if whole.contains(id) {
                continue;
            }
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
                Shape::Block(_) => {}
            }
        }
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
    fn move_lines(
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
            }
        }
        Ok(())
    }
}
