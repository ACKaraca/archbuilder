//! A storey as a readable plan.

use arc_base::ObjectId;
use archbuilder_model::{element_type as et, spatial, stair, types};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::layout::{Hosted, Layout, Region, Side, sub, unit};
use super::round;
use crate::agent::Answer;
use crate::agent::tools::{MAX_ANSWER, Toolbox, read, tool};
use crate::provider::Tool;

/// The most a plan takes, so that nothing is cut from the text of the answer.
const MOST: usize = MAX_ANSWER - 500;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StoreyPlan {
    /// The storey, by name or identifier. May be left out when only one storey has rooms.
    #[serde(default)]
    storey: Option<String>,
    /// Only this room with its walls and openings, by number, name or identifier.
    #[serde(default)]
    room: Option<String>,
}

pub(super) fn tools() -> Vec<Tool> {
    vec![tool::<StoreyPlan>(
        "storey_plan",
        "A storey as a compact plan: every room with number, name, area, size along x (east-west) \
         and y (north-south), and what is on its north, east, south and west side: the outside or \
         the neighbor, through which wall, with which doors and windows; every wall with type, \
         length and the rooms on both sides; stairs, elevators, columns and floors. Read it before \
         you change a building; the names and numbers in it can be used in the other tools. Give a \
         room for one room in full detail.",
    )]
}

fn opening(h: &Hosted) -> String {
    format!(
        "{} {} {}×{}",
        h.kind,
        h.name,
        round(h.item.width),
        round(h.item.height)
    )
}

/// What is on each side of a region.
fn sides(layout: &Layout, at: usize, region: &Region, detail: bool) -> Map<String, Value> {
    let mut out = Map::new();
    for side in Side::ALL {
        let mut list: Vec<String> = Vec::new();
        for edge in region.edges.iter().filter(|e| e.side() == side) {
            for across in layout.across(at, edge) {
                let mut text = match across.region {
                    Some(j) => layout.regions[j].label(),
                    None => "outside".to_owned(),
                };
                text.push_str(&format!(" ({}", layout.wall_name(edge.wall)));
                if detail {
                    text.push_str(&format!(", {} m", round(across.span.1 - across.span.0)));
                }
                for h in layout.along(edge, across.span) {
                    text.push_str(", ");
                    text.push_str(&opening(h));
                }
                text.push(')');
                list.push(text);
            }
        }
        if !list.is_empty() {
            out.insert(side.name().to_owned(), json!(list.join("; ")));
        }
    }
    out
}

impl Toolbox<'_> {
    pub(super) fn storey_plan(&self, input: &Value) -> Answer {
        let ask: StoreyPlan = read(input)?;
        let only = ask
            .room
            .as_deref()
            .map(|r| self.room(r, ask.storey.as_deref()))
            .transpose()?;
        let storey = match only {
            Some((_, storey)) => storey,
            None => self.storey(ask.storey.as_deref())?,
        };
        let layout = self.layout(storey);
        let only = only.map(|(id, _)| layout.of_room(id)).transpose()?;
        let mut rooms = Vec::new();
        let mut near: Vec<ObjectId> = Vec::new();
        for (at, region) in layout.regions.iter().enumerate() {
            if only.is_some_and(|o| o != at) {
                continue;
            }
            let [x, y] = region.size();
            let mut line = Map::new();
            line.insert("room".into(), json!(region.label()));
            if let Some(room) = &region.room {
                line.insert("id".into(), json!(room.id.to_string()));
            }
            line.insert("area".into(), json!(round(region.area)));
            line.insert("size".into(), json!(format!("{} × {}", round(x), round(y))));
            line.extend(sides(&layout, at, region, only.is_some()));
            rooms.push(Value::Object(line));
            near.extend(region.edges.iter().map(|e| e.wall));
        }
        // Rooms that no walls close are still there.
        let snapshot = self.workspace.snapshot();
        if only.is_none() {
            for object in spatial::children(&snapshot, types::ROOM, storey) {
                let shown = layout
                    .regions
                    .iter()
                    .any(|r| r.room.as_ref().is_some_and(|n| n.id == object.id));
                if !shown {
                    rooms.push(json!({
                        "room": self.name_of(object.id),
                        "id": object.id.to_string(),
                        "open": "no walls close it, or another room is in the same space",
                    }));
                }
            }
        }
        let walls: Vec<Value> = layout
            .walls
            .keys()
            .filter(|id| only.is_none() || near.contains(id))
            .filter_map(|id| self.wall_line(&layout, *id))
            .collect();
        let mut answer = json!({
            "storey": self.name_of(storey),
            "elevation": spatial::get(&snapshot, storey)
                .map(|s| round(spatial::storey_elevation(&snapshot, &s))),
            "rooms": rooms,
            "walls": walls,
        });
        if only.is_some() {
            let openings: Vec<Value> = layout
                .hosted
                .iter()
                .filter(|h| near.contains(&h.wall))
                .map(|h| json!({ "id": h.id.to_string(), "is": opening(h), "sill": round(h.item.sill) }))
                .collect();
            answer["openings"] = json!(openings);
        } else {
            self.rest(storey, &mut answer);
        }
        shorten(&mut answer);
        Ok(answer)
    }

    fn wall_line(&self, layout: &Layout, id: ObjectId) -> Option<Value> {
        let snapshot = self.workspace.snapshot();
        let wall = layout.wall(id)?;
        let object = spatial::get(&snapshot, id)?;
        let d = unit(sub(wall.end, wall.start))?;
        let runs = match (d[0].abs() < 1e-3, d[1].abs() < 1e-3) {
            _ if wall.is_arc() => "curved".to_owned(),
            (true, _) => "north-south".to_owned(),
            (_, true) => "east-west".to_owned(),
            _ => format!("turned {}°", round(d[1].atan2(d[0]).to_degrees())),
        };
        let [left, right] = layout.sides(id).map(|s| s.join(", "));
        Some(json!({
            "wall": layout.wall_name(id),
            "id": id.to_string(),
            "type": et::type_of_object(&snapshot, &object).map(|(_, t)| et::name(&t).to_owned()),
            "length": round(wall.length()),
            "runs": runs,
            "between": format!("{left} | {right}"),
        }))
    }

    /// The other parts of a storey.
    fn rest(&self, storey: ObjectId, answer: &mut Value) {
        let snapshot = self.workspace.snapshot();
        let list = |key: &str| spatial::children(&snapshot, key, storey);
        let stairs: Vec<Value> = list(types::STAIR)
            .iter()
            .map(|s| {
                let to = stair::Placed::of(&snapshot, s).and_then(|p| p.top_level);
                json!({
                    "id": s.id.to_string(),
                    "name": self.name_of(s.id),
                    "to": to.map(|l| self.name_of(l)),
                })
            })
            .collect();
        if !stairs.is_empty() {
            answer["stairs"] = json!(stairs);
        }
        let beside = self.outbuildings_on(storey);
        if !beside.is_empty() {
            answer["outbuildings"] = json!(beside);
        }
        for (key, name) in [
            (types::ELEVATOR, "elevators"),
            (types::SHAFT, "shafts"),
            (types::FLOOR, "floors"),
            (types::ROOF, "roofs"),
        ] {
            let found: Vec<Value> = list(key)
                .iter()
                .map(|o| json!({ "id": o.id.to_string(), "name": self.name_of(o.id) }))
                .collect();
            if !found.is_empty() {
                answer[name] = json!(found);
            }
        }
        for (key, name) in [
            (types::COLUMN, "columns"),
            (types::COMPONENT, "pieces_of_furniture_and_components"),
        ] {
            let count = list(key).len();
            if count > 0 {
                answer[name] = json!(count);
            }
        }
    }
}

/// Leaves out what matters least until the answer is small enough, and says so.
fn shorten(answer: &mut Value) {
    let long = |v: &Value| v.to_string().len() > MOST;
    if !long(answer) {
        return;
    }
    let mut cut = Vec::new();
    if let Some(walls) = answer["walls"].as_array() {
        cut.push(format!(
            "the list of {} walls: ask for one room to see its walls",
            walls.len()
        ));
        answer["walls"] = Value::Null;
    }
    if long(answer)
        && let Some(rooms) = answer["rooms"].as_array_mut()
    {
        for room in rooms.iter_mut().filter_map(Value::as_object_mut) {
            room.remove("id");
        }
        cut.push("the identifiers of the rooms: use their numbers".to_owned());
    }
    let all = answer["rooms"].as_array().map_or(0, Vec::len);
    while long(answer) {
        let Some(rooms) = answer["rooms"].as_array_mut().filter(|r| r.len() > 1) else {
            break;
        };
        rooms.truncate(rooms.len() * 9 / 10);
    }
    let kept = answer["rooms"].as_array().map_or(0, Vec::len);
    if kept < all {
        cut.push(format!("{} rooms", all - kept));
    }
    answer["left_out"] = json!(cut);
}
