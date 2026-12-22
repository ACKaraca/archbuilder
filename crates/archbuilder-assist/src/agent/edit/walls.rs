//! Walls: moved with what is joined to them, given another type, taken away.

use arc_base::ObjectId;
use archbuilder_model::{spatial, types};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::layout::{Layout, P, Side, dot, plus, sub, unit};
use super::slide::{Run, runs};
use super::{ids, round};
use crate::agent::Answer;
use crate::agent::tools::{Toolbox, read, tool};
use crate::provider::Tool;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MoveWall {
    /// The wall, by identifier or name. The whole wall moves.
    #[serde(default)]
    wall: Option<String>,
    /// Instead of the wall: the two rooms it stands between. Only the stretch between them moves.
    #[serde(default)]
    #[schemars(length(max = 2))]
    between: Vec<String>,
    /// The storey, when a name is not the only one.
    #[serde(default)]
    storey: Option<String>,
    /// How far it moves, in meters.
    distance: f64,
    /// Where to: `north`, `south`, `east`, `west`, or a room beside the wall, which gets smaller.
    toward: String,
    /// Whether a wall to another dwelling or to the common corridor may move, in a building with
    /// several dwellings. Only when the person asks for that: the neighbors lose or get the area.
    #[serde(default, rename = "from_neighbor_dwelling")]
    _across: bool,
}

/// The walls of a storey by what they do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Which {
    /// Those with a room on one side only.
    Exterior,
    /// Those with rooms on both sides.
    Interior,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChangeWalls {
    /// The walls, by identifier, name or `$found`.
    #[serde(default)]
    walls: Vec<String>,
    /// Instead of a list: all exterior or all interior walls.
    #[serde(default)]
    which: Option<Which>,
    /// The storey; every storey when absent.
    #[serde(default)]
    storey: Option<String>,
    /// The wall type they get, by name or identifier.
    #[serde(default, rename = "type")]
    type_: Option<String>,
    /// Takes the walls away, with their doors and windows.
    #[serde(default)]
    delete: bool,
}

pub(super) fn tools() -> Vec<Tool> {
    vec![
        tool::<MoveWall>(
            "move_wall",
            "Moves an inner wall sideways. Walls, doors, windows and rooms joined to it follow, \
             and furniture in its way is set out again. A facade is moved with `extend_building`.",
        ),
        tool::<ChangeWalls>(
            "change_walls",
            "Gives walls another type, or deletes them. A wall between two rooms goes with \
             `merge_rooms`.",
        ),
    ]
}

/// A wall gets no step smaller than this, in meters.
const LEAST_STEP: f64 = 0.2;

/// The side a word names, in English or Turkish.
pub(super) fn side_of(word: &str) -> Option<Side> {
    let same = archbuilder_model::names::same;
    Side::ALL.into_iter().find(|s| {
        let other = match s {
            Side::North => "kuzey",
            Side::South => "güney",
            Side::East => "doğu",
            Side::West => "batı",
        };
        same(s.name(), word) || same(other, word)
    })
}

impl Toolbox<'_> {
    pub(super) fn move_wall(&mut self, input: &Value) -> Answer {
        let ask: MoveWall = read(input)?;
        if !ask.distance.is_finite() || ask.distance.abs() < 0.005 {
            return Err("give a distance in meters".to_owned());
        }
        match (&ask.wall, ask.between.as_slice()) {
            (Some(wall), []) => {
                let storey = ask
                    .storey
                    .as_deref()
                    .map(|s| self.storey(Some(s)))
                    .transpose()?;
                let id = self.one(types::WALL, wall, storey)?;
                let snapshot = self.workspace.snapshot();
                let storey = crate::agent::query::storey_of(&snapshot, id)
                    .ok_or("the wall stands on no storey")?
                    .id;
                self.move_whole(storey, id, &ask)
            }
            (None, [a, b]) => self.move_between(a, b, &ask),
            _ => Err("give the wall, or the two rooms it stands between".to_owned()),
        }
    }

    /// Which way `toward` is across a wall that runs along `d`.
    fn way(&self, layout: &Layout, ask: &MoveWall, wall: ObjectId, d: P) -> Result<P, String> {
        let n = [-d[1], d[0]];
        let sign = if let Some(side) = side_of(&ask.toward) {
            let along = dot(n, side.direction());
            if along.abs() < 0.5 {
                return Err(format!(
                    "{} runs toward the {}; it moves across that",
                    layout.wall_name(wall),
                    side.name()
                ));
            }
            along
        } else {
            let id = self.one(types::ROOM, &ask.toward, Some(layout.storey))?;
            let edge = layout.regions[layout.of_room(id)?]
                .edges
                .iter()
                .find(|e| e.wall == wall)
                .ok_or("the wall is not beside that room")?;
            // The room is on the left of its edges.
            -dot(n, edge.outward())
        };
        let by = ask.distance * sign.signum();
        Ok([n[0] * by, n[1] * by])
    }

    fn move_between(&mut self, a: &str, b: &str, ask: &MoveWall) -> Answer {
        let (a, storey) = self.room(a, ask.storey.as_deref())?;
        let (b, other) = self.room(b, ask.storey.as_deref())?;
        if storey != other || a == b {
            return Err("the two must be different rooms on one storey".to_owned());
        }
        self.edit(|t| {
            let before = t.contents(storey);
            let layout = t.layout(storey);
            let (from, to) = (layout.of_room(a)?, layout.of_room(b)?);
            let beside = |run: &Run| -> f64 {
                run.edges
                    .iter()
                    .flat_map(|e| layout.across(from, e))
                    .filter(|x| x.region == Some(to))
                    .map(|x| x.span.1 - x.span.0)
                    .sum()
            };
            let run = runs(&layout.regions[from])
                .into_iter()
                .max_by(|x, y| beside(x).total_cmp(&beside(y)))
                .filter(|r| beside(r) > 0.0)
                .ok_or("there is no wall between these rooms")?;
            let edge = run.edges[0];
            let by = dot(
                t.way(&layout, ask, edge.wall, edge.direction())?,
                edge.outward(),
            );
            let mut notes = t.slide_side(&layout, from, &run, by)?;
            notes.extend(t.refit(storey, &before)?);
            let mut answer = Map::new();
            answer.insert(
                "done".into(),
                json!(format!(
                    "the wall between {} and {} moved {} m",
                    layout.regions[from].label(),
                    layout.regions[to].label(),
                    round(by.abs())
                )),
            );
            if !notes.is_empty() {
                answer.insert("also".into(), json!(notes));
            }
            Ok(answer)
        })
    }

    /// Moves a wall in its whole length. Gives what moved along.
    fn slide_whole(&mut self, layout: &Layout, id: ObjectId, by: P) -> Result<Vec<String>, String> {
        let wall = *layout.wall(id).ok_or("the wall cannot be read")?;
        let d = unit(sub(wall.end, wall.start))
            .filter(|_| !wall.is_arc())
            .ok_or("a curved wall cannot be moved sideways")?;
        let sides: Vec<(usize, Run)> = layout
            .regions
            .iter()
            .enumerate()
            .flat_map(|(k, r)| runs(r).into_iter().map(move |run| (k, run)))
            .filter(|(_, run)| run.edges.iter().any(|e| e.wall == id))
            .collect();
        let (mut notes, mut homeless) = (Vec::new(), Vec::new());
        // The rooms behind the wall get larger; what their sides may do, the wall may do.
        for (k, run) in &sides {
            let out = dot(by, run.edges[0].outward());
            self.may_slide(layout, *k, run, out, None)?;
        }
        for (_, run) in sides
            .iter()
            .filter(|(_, r)| dot(by, r.edges[0].outward()) > 0.0)
        {
            let out = dot(by, run.edges[0].outward());
            let (moved, doors) = self.carry_openings(layout, run, out)?;
            notes.extend(moved);
            homeless.extend(doors);
        }
        // The walls this one goes on into stay; a step closes the line.
        let mut corners = Vec::new();
        for end in [wall.start, wall.end] {
            let meets = layout.walls.iter().find(|(o, (_, w))| {
                let across = unit(sub(w.end, w.start)).is_some_and(|u| dot(u, d).abs() < 1e-3);
                **o != id
                    && across
                    && archbuilder_model::join::baseline_distance(w, end)
                        <= archbuilder_model::join::JOIN_TOLERANCE
            });
            if let Some((side, _)) = meets {
                corners.push((end, *side));
            }
        }
        self.shift(&[id], by)?;
        for (end, side) in corners {
            self.close_step(layout.storey, end, plus(end, by, 1.0), side)?;
        }
        for (k, run) in &sides {
            let out = dot(by, run.edges[0].outward());
            self.seat_rooms(layout, *k, run, out)?;
        }
        notes.extend(self.rehang(layout.storey, homeless)?);
        Ok(notes)
    }

    /// Moves a side; for a step too small for a piece of wall, the whole wall it is a part of.
    pub(super) fn slide_side(
        &mut self,
        layout: &Layout,
        at: usize,
        run: &Run,
        by: f64,
    ) -> Result<Vec<String>, String> {
        if let [edge] = run.edges.as_slice()
            && by.abs() < LEAST_STEP
            && layout
                .wall(edge.wall)
                .is_some_and(|w| w.length() > run.length() + 0.5)
        {
            let mut notes =
                self.slide_whole(layout, edge.wall, plus([0.0; 2], edge.outward(), by))?;
            notes.push(format!(
                "{} moved in its whole length, because {} m is too little for a step in it",
                layout.wall_name(edge.wall),
                round(by.abs())
            ));
            return Ok(notes);
        }
        self.slide(layout, at, run, by)
    }

    fn move_whole(&mut self, storey: ObjectId, id: ObjectId, ask: &MoveWall) -> Answer {
        self.edit(|t| {
            let before = t.contents(storey);
            let layout = t.layout(storey);
            let wall = *layout.wall(id).ok_or("the wall cannot be read")?;
            let d = unit(sub(wall.end, wall.start))
                .filter(|_| !wall.is_arc())
                .ok_or("a curved wall cannot be moved sideways")?;
            let by = t.way(&layout, ask, id, d)?;
            let mut notes = t.slide_whole(&layout, id, by)?;
            notes.extend(t.refit(storey, &before)?);
            let mut answer = Map::new();
            answer.insert(
                "done".into(),
                json!(format!(
                    "{} moved {} m {}",
                    layout.wall_name(id),
                    round(ask.distance.abs()),
                    Side::of(by).name()
                )),
            );
            if !notes.is_empty() {
                answer.insert("also".into(), json!(notes));
            }
            Ok(answer)
        })
    }

    pub(super) fn change_walls(&mut self, input: &Value) -> Answer {
        let ask: ChangeWalls = read(input)?;
        if ask.walls.is_empty() == ask.which.is_none() {
            return Err("give the walls, or which: exterior or interior".to_owned());
        }
        if ask.type_.is_some() == ask.delete {
            return Err("give a type, or delete".to_owned());
        }
        let snapshot = self.workspace.snapshot();
        let storey = ask
            .storey
            .as_deref()
            .map(|s| self.storey(Some(s)))
            .transpose()?;
        let mut walls = Vec::new();
        for text in &ask.walls {
            for id in self.named(types::WALL, text, storey)? {
                if !walls.contains(&id) {
                    walls.push(id);
                }
            }
        }
        if let Some(which) = ask.which {
            for s in spatial::objects(&snapshot, types::STOREY) {
                if storey.is_some_and(|w| w != s.id) {
                    continue;
                }
                let layout = self.layout(s.id);
                walls.extend(layout.walls.keys().copied().filter(|id| {
                    let sides = layout.sides(*id);
                    let open = sides.iter().filter(|l| *l == &["outside"]).count();
                    match which {
                        Which::Exterior => open == 1,
                        Which::Interior => open == 0,
                    }
                }));
            }
        }
        if walls.is_empty() {
            return Err("there are no such walls".to_owned());
        }
        let storeys = self.storeys_of(&walls);
        if let Some(wanted) = &ask.type_ {
            let kind = self.one(types::WALL_TYPE, wanted, None)?;
            return self.edit(|t| {
                let before: Vec<_> = storeys.iter().map(|s| (*s, t.contents(*s))).collect();
                t.act(
                    "archbuilder.type.assign",
                    json!({ "type": kind.to_string(), "objects": ids(&walls) }),
                )?;
                let mut notes = Vec::new();
                for (storey, contents) in before {
                    notes.extend(t.refit(storey, &contents)?);
                }
                let done = format!("{} walls are now {}", walls.len(), t.name_of(kind));
                let mut answer = Map::from_iter([("done".to_owned(), json!(done))]);
                if !notes.is_empty() {
                    answer.insert("also".into(), json!(notes));
                }
                Ok(answer)
            });
        }
        self.edit(|t| {
            let closed = |t: &Self| -> Vec<(ObjectId, String)> {
                storeys
                    .iter()
                    .flat_map(|s| t.layout(*s).regions)
                    .filter_map(|r| r.room.map(|n| (n.id, n.label)))
                    .collect()
            };
            let before = closed(t);
            t.act("archbuilder.wall.delete", json!({ "walls": ids(&walls) }))?;
            let after = closed(t);
            let open: Vec<&str> = before
                .iter()
                .filter(|(id, _)| !after.iter().any(|(o, _)| o == id))
                .map(|(_, l)| l.as_str())
                .collect();
            if !open.is_empty() {
                return Err(format!(
                    "without the walls {} would not be closed any more; `merge_rooms` joins two \
                     rooms",
                    open.join(", ")
                ));
            }
            let done = format!("{} walls deleted", walls.len());
            Ok(Map::from_iter([("done".to_owned(), json!(done))]))
        })
    }

    /// The storeys the objects stand on, each once.
    pub(super) fn storeys_of(&self, objects: &[ObjectId]) -> Vec<ObjectId> {
        let snapshot = self.workspace.snapshot();
        let mut out: Vec<ObjectId> = objects
            .iter()
            .filter_map(|id| crate::agent::query::storey_of(&snapshot, *id).map(|s| s.id))
            .collect();
        out.sort();
        out.dedup();
        out
    }
}
