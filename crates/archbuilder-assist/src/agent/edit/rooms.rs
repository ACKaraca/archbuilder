//! Rooms: other sizes, one into two, two into one, another use, a door between two.

use arc_base::ObjectId;
use archbuilder_model::{room, spatial, types};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::furnish::Contents;
use super::layout::{Across, Edge, Layout, P, Side, dot, extents, inside, length, plus, sub};
use super::slide::{Run, runs};
use super::{id_of, round, uses};
use crate::Rules;
use crate::agent::Answer;
use crate::agent::tools::{Toolbox, read, tool};
use crate::catalog::Catalog;
use crate::plan::Use;
use crate::provider::Tool;

/// The space beside a door to the next wall.
const JAMB: f64 = 0.15;
/// The free floor on both sides of a new door.
const FRONT: f64 = 0.7;
/// The price of a side that is a facade.
const FACADE: f64 = 100.0;
/// The part of its area a room gets when it is to be larger and nobody says how much.
const LITTLE: f64 = 0.15;
/// The part of its area no other room gives for that.
const MUCH: f64 = 0.25;
/// The width of a door when none is given.
const DOOR_WIDTH: f64 = 0.9;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ResizeRoom {
    /// The room, by number, name or identifier.
    room: String,
    /// The storey, when the room is not the only one of that name.
    #[serde(default)]
    storey: Option<String>,
    /// The area it gets, in square meters.
    #[serde(default)]
    area: Option<f64>,
    /// The area it gains, in square meters; negative to make it smaller.
    #[serde(default)]
    add_area: Option<f64>,
    /// The clear size it gets from west to east, in meters.
    #[serde(default)]
    width: Option<f64>,
    /// The clear size it gets from south to north, in meters.
    #[serde(default)]
    depth: Option<f64>,
    /// How far the wall on `side` moves outward, in meters; negative for inward.
    #[serde(default)]
    distance: Option<f64>,
    /// The side whose wall moves; the best one when absent.
    #[serde(default)]
    side: Option<Side>,
    /// Whether a wall to another dwelling or to the common corridor may move, in a building with
    /// several dwellings. Only when the person asks for that: the neighbors lose or get the area.
    #[serde(default, rename = "from_neighbor_dwelling")]
    _across: bool,
    /// Rooms that must keep their size, by number, name or identifier; a name means every room
    /// of that name on the storey. The space then comes from others.
    #[serde(default, rename = "keep")]
    _keep: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SplitRoom {
    /// The room, by number, name or identifier.
    room: String,
    /// The storey, when the room is not the only one of that name.
    #[serde(default)]
    storey: Option<String>,
    /// The side of the room where the new room is; one end of its longer direction when absent.
    #[serde(default)]
    side: Option<Side>,
    /// The area of the new room, in square meters; half when absent.
    #[serde(default)]
    area: Option<f64>,
    /// The clear depth of the new room from that side, in meters, instead of the area.
    #[serde(default)]
    size: Option<f64>,
    /// The use of the new room; the same as before when absent.
    #[serde(default, rename = "use")]
    use_: Option<Use>,
    /// The name of the new room; the usual name of its use when absent.
    #[serde(default)]
    name: Option<String>,
    /// Whether a door joins the two rooms; when absent, one is made if a part has no other door.
    #[serde(default)]
    door: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MergeRooms {
    /// The room that stays, by number, name or identifier.
    room: String,
    /// The room beside it that becomes part of it.
    with: String,
    /// The storey, when a name is not the only one.
    #[serde(default)]
    storey: Option<String>,
    /// A new name for the room.
    #[serde(default)]
    name: Option<String>,
    /// Whether the two may be of different dwellings. Only when the person asks for that.
    #[serde(default, rename = "from_neighbor_dwelling")]
    _across: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChangeRoom {
    /// The room, by number, name or identifier.
    room: String,
    /// The storey, when the room is not the only one of that name.
    #[serde(default)]
    storey: Option<String>,
    /// The new use. The room gets its usual name, when none is given, and other furniture.
    #[serde(default, rename = "use")]
    use_: Option<Use>,
    /// The new name. One that tells another use brings the furniture of that use.
    #[serde(default)]
    name: Option<String>,
    /// Whether the furniture stays as it is. Only when the person asks for that.
    #[serde(default)]
    keep_furniture: bool,
    /// The new number; it stays when absent.
    #[serde(default)]
    number: Option<String>,
}

/// What joins two rooms.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Joint {
    /// A door with one leaf.
    #[default]
    Door,
    /// A door with two leaves.
    DoubleDoor,
    /// A sliding door.
    SlidingDoor,
    /// An opening without a door.
    Opening,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ConnectRooms {
    /// The room, by number, name or identifier.
    room: String,
    /// The room beside it, or `outside`.
    with: String,
    /// The storey, when a name is not the only one.
    #[serde(default)]
    storey: Option<String>,
    /// What to make.
    #[serde(default)]
    kind: Joint,
    /// The clear width in meters.
    #[serde(default)]
    width: Option<f64>,
}

pub(super) fn tools() -> Vec<Tool> {
    vec![
        tool::<ResizeRoom>(
            "resize_room",
            "Makes a room larger or smaller by moving one of its inner walls: to an area, by an \
             area, to a width or a depth, or by a distance on a side. The rooms behind that wall \
             give or take the space; walls, doors and furniture follow, and the answer names the \
             rooms that gave space first. Rooms the person does not want smaller go in `keep`. \
             Give at most one of area, add_area, width, depth and distance (with side). When the \
             person gives no figure (\"a little larger\", \"roomier\") give none: the room gets \
             about 15 % more, inside the building.",
        ),
        tool::<SplitRoom>(
            "split_room",
            "Divides a room with a wall and places a new room in one part, with its number and \
             furniture and a door where one is needed.",
        ),
        tool::<MergeRooms>(
            "merge_rooms",
            "Takes away the wall between two rooms, with its doors, so that they become one.",
        ),
        tool::<ChangeRoom>(
            "change_room",
            "Gives a room another use, name or number. With another use, given or told by the new \
             name, it is furnished again. A room for treatment, dressings or vaccination has the \
             use `consulting` and its own name.",
        ),
        tool::<ConnectRooms>(
            "connect_rooms",
            "Makes a door or an opening in the wall between two rooms, or to the outside, where \
             there is a clear place for it.",
        ),
    ]
}

/// A part of the plan in the direction of a side: how far a point is from the side, inward.
fn cut_area(polygon: &[P], n: P, line: f64) -> f64 {
    // The area of the part whose distance along `n` is at least `line` (Sutherland–Hodgman).
    let mut out: Vec<P> = Vec::new();
    let count = polygon.len();
    for k in 0..count {
        let (a, b) = (polygon[k], polygon[(k + 1) % count]);
        let (da, db) = (dot(a, n) - line, dot(b, n) - line);
        if da >= 0.0 {
            out.push(a);
        }
        if (da > 0.0) != (db > 0.0) && (da - db).abs() > 1e-12 {
            out.push(plus(a, sub(b, a), da / (da - db)));
        }
    }
    archbuilder_model::floor::signed_area(&out).abs()
}

impl Toolbox<'_> {
    #[allow(
        clippy::too_many_lines,
        reason = "one request: the side, the distance, the move, the answer"
    )]
    pub(super) fn resize_room(&mut self, input: &Value) -> Answer {
        let ask: ResizeRoom = read(input)?;
        let given = [ask.area, ask.add_area, ask.width, ask.depth, ask.distance];
        if given.iter().flatten().count() > 1 {
            return Err("give one of area, add_area, width, depth and distance".to_owned());
        }
        if ask.distance.is_some() && ask.side.is_none() {
            return Err("say on which side the wall moves".to_owned());
        }
        let (id, storey) = self.room(&ask.room, ask.storey.as_deref())?;
        self.edit(|t| {
            let before = t.contents(storey);
            let layout = t.layout(storey);
            let at = layout.of_room(id)?;
            let region = &layout.regions[at];
            let size = region.size();
            // Without a figure a room gets a little more, or what of it fits.
            if given.iter().all(Option::is_none) {
                let mut found = Err(String::new());
                for part in [LITTLE, LITTLE * 0.66, LITTLE * 0.33] {
                    let more = region.area * part;
                    found = t.a_little(&layout, id, more, ask.side, &before);
                    if found.is_ok() {
                        break;
                    }
                }
                // Then with parts of walls, which give a room with a recess.
                for part in [LITTLE, LITTLE * 0.33] {
                    if found.is_ok() {
                        break;
                    }
                    let more = region.area * part;
                    found = t.attempt(|t| {
                        let (done, mut notes) = t.give_area(storey, id, more, ask.side)?;
                        notes.extend(t.refit(storey, &before)?);
                        t.little_lost(&layout)?;
                        t.gave(&layout, Some(id), &done.join("; "), notes)
                    });
                }
                return found;
            }
            if let Some(more) = ask.add_area.or(ask.area.map(|a| a - region.area)) {
                if region.area + more < 0.5 {
                    return Err("nothing would be left of the room".to_owned());
                }
                if more.abs() < 0.05 {
                    return Err("the room has that size already".to_owned());
                }
                let (done, mut notes) = t.give_area(storey, id, more, ask.side)?;
                notes.extend(t.refit(storey, &before)?);
                return t.gave(&layout, Some(id), &done.join("; "), notes);
            }
            let by = match (ask.width, ask.depth) {
                (Some(w), _) => w - size[0],
                (_, Some(d)) => d - size[1],
                _ => ask.distance.unwrap_or(0.0),
            };
            if ask.width.or(ask.depth).is_some_and(|v| v < 0.3) {
                return Err("nothing would be left of the room".to_owned());
            }
            let mut sides: Vec<(f64, Run)> = runs(region)
                .into_iter()
                .filter(|r| ask.side.is_none_or(|s| s == r.side()))
                .filter(|r| ask.width.is_none() || r.side().along_x())
                .filter(|r| ask.depth.is_none() || !r.side().along_x())
                .map(|r| (t.price(&layout, at, &r, by), r))
                .collect();
            sides.sort_by(|a, b| a.0.total_cmp(&b.0));
            if ask.side.is_none() && sides.iter().any(|(p, _)| *p < FACADE) {
                sides.retain(|(p, _)| *p < FACADE);
            }
            if sides.is_empty() {
                return Err("the room has no wall on that side".to_owned());
            }
            let mut reasons: Vec<String> = Vec::new();
            let mut open = Vec::new();
            for (_, run) in &sides {
                if by.abs() < 0.005 {
                    return Err("the room has that size already".to_owned());
                }
                // A way everybody uses is made narrow only when the person names the side.
                let narrow = t.narrow_way(&layout, at, run, by);
                if let (None, Some(reason)) = (ask.side, &narrow) {
                    reasons.push(format!("{}: {reason}", run.side().name()));
                    continue;
                }
                open.push(run);
                let done = t.attempt(|t| {
                    let mut notes = t.slide_side(&layout, at, run, by)?;
                    notes.extend(t.refit(storey, &before)?);
                    Ok(notes)
                });
                match done {
                    Ok(mut notes) => {
                        notes.extend(narrow);
                        let done = format!(
                            "the {} wall of {} moved {} m {}",
                            run.side().name(),
                            region.label(),
                            round(by.abs()),
                            if by > 0.0 { "outward" } else { "inward" }
                        );
                        return t.gave(&layout, Some(id), &done, notes);
                    }
                    Err(reason) => {
                        reasons.push(format!("{}: {reason}", run.side().name()));
                    }
                }
            }
            // What would work, so that the next try is not a guess.
            let calls = t.workspace.calls.len();
            let mut most = None;
            for part in [0.75, 0.5, 0.25] {
                for run in &open {
                    let by = by * part;
                    let works = t
                        .attempt(|t| t.slide(&layout, at, run, by).map(|_| ()))
                        .is_ok();
                    t.back_to(calls)?;
                    if works && most.is_none() {
                        most = Some(format!(
                            " Moving the {} wall by {} m would work, which is {} m².",
                            run.side().name(),
                            round(by),
                            round(by * run.length())
                        ));
                    }
                }
                if most.is_some() {
                    break;
                }
            }
            reasons.dedup();
            Err(format!(
                "no wall can move that far. {}.{}",
                reasons.join("; "),
                most.unwrap_or_default()
            ))
        })
    }

    /// Gives a room about `more` square meters with one whole inner wall, so that nothing gets a
    /// recess and no neighbor loses much.
    fn a_little(
        &mut self,
        layout: &Layout,
        id: ObjectId,
        more: f64,
        side: Option<Side>,
        before: &Contents,
    ) -> Result<Map<String, Value>, String> {
        let at = layout.of_room(id)?;
        let region = &layout.regions[at];
        let mut ways: Vec<(f64, f64, Run)> = runs(region)
            .into_iter()
            .filter(|r| side.is_none_or(|s| s == r.side()))
            .map(|r| (more / r.length(), r))
            .filter(|(by, r)| self.narrow_way(layout, at, r, *by).is_none())
            .map(|(by, r)| (self.price(layout, at, &r, by), by, r))
            .filter(|(price, ..)| *price < FACADE)
            .collect();
        ways.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut found = Err("no wall can move that far".to_owned());
        for (_, by, run) in &ways {
            found = self.attempt(|t| {
                let mut notes = t.slide_side(layout, at, run, *by)?;
                notes.extend(t.refit(layout.storey, before)?);
                t.little_lost(layout)?;
                let done = format!(
                    "the {} wall of {} moved {} m {}",
                    run.side().name(),
                    region.label(),
                    round(*by),
                    "outward"
                );
                t.gave(layout, Some(id), &done, notes)
            });
            if found.is_ok() {
                break;
            }
        }
        found
    }

    /// "Meeting room 3" for a second "Meeting room 1", counted in the same dwelling.
    fn next_of(&self, name: &str, home: Option<&str>) -> String {
        let count = |name: &str| -> Option<(String, u32)> {
            let (stem, n) = name.rsplit_once(' ')?;
            Some((stem.to_owned(), n.parse().ok()?))
        };
        let Some((stem, _)) = count(name) else {
            return name.to_owned();
        };
        let last = spatial::objects(&self.workspace.snapshot(), types::ROOM)
            .iter()
            .filter_map(|o| room::Room::from_values(&o.values))
            .filter(|r| r.department.as_deref() == home)
            .filter_map(|r| count(&r.name))
            .filter(|(s, _)| *s == stem)
            .map(|(_, n)| n)
            .max();
        format!("{stem} {}", last.unwrap_or(1) + 1)
    }

    /// Refuses when a room lost a good part of what it was.
    fn little_lost(&self, old: &Layout) -> Result<(), String> {
        let now = self.layout(old.storey);
        for was in &old.regions {
            let Some(room) = &was.room else { continue };
            let left = now.of_room(room.id).map_or(0.0, |k| now.regions[k].area);
            if left < was.area * (1.0 - MUCH) {
                return Err(format!("{} would lose too much", was.label()));
            }
        }
        Ok(())
    }

    /// The answer of a move: the rooms that gave space, without the one it was about, before what
    /// was `done`.
    pub(super) fn gave(
        &self,
        old: &Layout,
        about: Option<ObjectId>,
        done: &str,
        notes: Vec<String>,
    ) -> Result<Map<String, Value>, String> {
        let now = self.layout(old.storey);
        let mut parts: Vec<String> = Vec::new();
        for was in &old.regions {
            let Some(room) = was.room.as_ref().filter(|r| Some(r.id) != about) else {
                continue;
            };
            let left = now.of_room(room.id).map_or(0.0, |at| now.regions[at].area);
            if was.area - left > 0.05 {
                if self.keep.contains(&room.id) {
                    return Err(format!("{} keeps its size", was.label()));
                }
                parts.push(format!(
                    "{} gave {} m²",
                    was.label(),
                    round(was.area - left)
                ));
            }
        }
        parts.push(done.to_owned());
        let mut answer = Map::from_iter([("done".to_owned(), json!(parts.join("; ")))]);
        if !notes.is_empty() {
            answer.insert("also".into(), json!(notes));
        }
        Ok(answer)
    }

    /// Why a corridor or a hall behind a side would become too narrow when the side moves.
    fn narrow_way(&self, layout: &Layout, at: usize, run: &Run, by: f64) -> Option<String> {
        let rules = Rules::named(if self.turkish() { "tr" } else { "default" }).ok()?;
        for edge in run.edges.iter().filter(|_| by > 0.0) {
            let n = edge.outward();
            let thick = layout.wall(edge.wall).map_or(0.0, |w| w.thickness);
            for across in layout.across(at, edge) {
                let next = &layout.regions[across.region?];
                let key = match next.room.as_ref().and_then(|r| uses::of_name(&r.name)) {
                    Some(Use::Corridor) => "corridor.min_width.residential",
                    Some(Use::Hall) => "hall.min_width",
                    _ => continue,
                };
                let middle = f64::midpoint(across.span.0, across.span.1);
                let from = plus(plus(edge.a, edge.direction(), middle), n, thick);
                let left = next.depth(from, n) - by;
                if left + 0.005 < rules.num(key) {
                    return Some(format!(
                        "{} would be only {} m wide there; {} m are usual at least",
                        next.label(),
                        round(left),
                        rules.num(key)
                    ));
                }
            }
        }
        None
    }

    /// How little one wants to move a side: what the rooms behind lose, and how much has to be
    /// rebuilt.
    pub(super) fn price(&self, layout: &Layout, at: usize, run: &Run, by: f64) -> f64 {
        let mut price = by.abs();
        for edge in &run.edges {
            for across in layout.across(at, edge) {
                let Some(j) = across.region else {
                    price += FACADE;
                    continue;
                };
                let next = &layout.regions[j];
                let use_ = next.room.as_ref().and_then(|r| uses::of_name(&r.name));
                let takes = by * (across.span.1 - across.span.0);
                if by > 0.0 {
                    price += match use_ {
                        None => 5.0,
                        Some(Use::Stair | Use::Elevator | Use::Services) => 20.0,
                        Some(Use::Corridor | Use::Hall | Use::Lobby) => 4.0,
                        Some(u) => match uses::rule_key(u) {
                            Some(_) => 10.0 * takes / next.area.max(0.1),
                            None => 5.0 * takes / next.area.max(0.1),
                        },
                    };
                }
                // A wall that goes on is cut.
                if across.span.1 - across.span.0 < edge.length() - 0.3 {
                    price += 0.5;
                }
            }
        }
        price
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one request: the line, the wall, the two rooms, the door"
    )]
    pub(super) fn split_room(&mut self, input: &Value) -> Answer {
        let ask: SplitRoom = read(input)?;
        let (id, storey) = self.room(&ask.room, ask.storey.as_deref())?;
        self.edit(|t| {
            let before = t.contents(storey);
            let layout = t.layout(storey);
            let at = layout.of_room(id)?;
            let region = &layout.regions[at];
            let size = region.size();
            let side = ask.side.unwrap_or(if size[0] >= size[1] {
                Side::East
            } else {
                Side::North
            });
            // The direction toward the side, from the room's own walls: a building may be turned.
            let n = region
                .edges
                .iter()
                .filter(|e| e.side() == side)
                .max_by(|a, b| a.length().total_cmp(&b.length()))
                .map(Edge::outward)
                .ok_or("the room has no wall on that side")?;
            let along: Vec<f64> = region.polygon.iter().map(|p| dot(*p, n)).collect();
            let far = along.iter().copied().fold(f64::MIN, f64::max);
            let near = along.iter().copied().fold(f64::MAX, f64::min);
            let half = partition_half(t);
            let area = |line: f64| cut_area(&region.polygon, n, line);
            let line = match (ask.size, ask.area) {
                (Some(size), _) => far - size - half,
                (None, wanted) => {
                    let whole = region.area;
                    let wanted = wanted.unwrap_or(whole / 2.0);
                    // The area grows as the line goes away from the side.
                    let (mut low, mut high) = (near, far);
                    for _ in 0..60 {
                        let middle = f64::midpoint(low, high);
                        if area(middle + half) > wanted {
                            low = middle;
                        } else {
                            high = middle;
                        }
                    }
                    f64::midpoint(low, high)
                }
            };
            if line - half - near < 0.5 || far - line - half < 0.5 {
                return Err(format!(
                    "{} is {} m deep in that direction; a part would be narrower than 0.5 m",
                    region.label(),
                    round(far - near)
                ));
            }
            let (moved, ends) = t.partition_line(&layout, at, n, line, half)?;
            let kind = Catalog::read(&t.workspace.snapshot()).get("wall.partition");
            let mut params = json!({
                "start": ends[0], "end": ends[1], "storey": storey.to_string(),
            });
            if let Some(kind) = kind {
                params["type"] = json!(kind.to_string());
            }
            let wall = id_of(&t.act("archbuilder.wall.create", params)?, "wall")?;
            let now = t.layout(storey);
            let part = |toward: f64| {
                let middle = [
                    f64::midpoint(ends[0][0], ends[1][0]),
                    f64::midpoint(ends[0][1], ends[1][1]),
                ];
                let p = plus(middle, n, toward * (half + 0.1));
                now.regions.iter().position(|r| inside(&r.polygon, p))
            };
            let (Some(new), Some(rest)) = (part(1.0), part(-1.0)) else {
                return Err("the wall does not divide the room".to_owned());
            };
            if new == rest {
                return Err("the wall does not divide the room".to_owned());
            }
            let pole = |k: usize| {
                room::pole_of(std::slice::from_ref(&now.regions[k].polygon))
                    .ok_or_else(|| "a part has no place for its label".to_owned())
            };
            let (old_point, old_name) = region
                .room
                .as_ref()
                .map(|r| (r.point, r.name.clone()))
                .ok_or("the room has no name")?;
            if !inside(&now.regions[rest].polygon, old_point) {
                t.shift(&[id], sub(pole(rest)?, old_point))?;
            }
            let name = ask.name.clone().unwrap_or_else(|| match ask.use_ {
                Some(u) => uses::name(u, t.turkish()).to_owned(),
                None => t.next_of(
                    &old_name,
                    region.room.as_ref().and_then(|r| r.home.as_deref()),
                ),
            });
            let department = spatial::get(&t.workspace.snapshot(), id)
                .and_then(|o| room::Room::from_values(&o.values))
                .and_then(|r| r.department);
            let mut params = json!({
                "storey": storey.to_string(), "points": [pole(new)?], "name": name,
            });
            if let Some(department) = department {
                params["department"] = json!(department);
            }
            if let Some(number) = t.free_number(storey) {
                params["number"] = json!(number);
            }
            t.act("archbuilder.room.place", params)?;
            let now = t.layout(storey);
            let placed = now.regions[new]
                .room
                .clone()
                .ok_or("the new room was not placed")?;
            let mut answer = Map::new();
            let mut done = format!(
                "{} is divided; the new room {} is on the {} side",
                region.label(),
                placed.label,
                side.name()
            );
            if moved {
                done.push_str("; the wall stands beside a window or door, not exactly where asked");
            }
            // Every part needs a way in from inside: from a hall beside it, else from the other.
            if ask.door == Some(true) {
                t.join(&now, new, Some(rest), Joint::Door, None)?;
                done.push_str(", with a door between them");
            } else if ask.door.is_none() {
                for (part, other) in [(new, rest), (rest, new)] {
                    let now = t.layout(storey);
                    if now.joined(part) {
                        continue;
                    }
                    let to = now.halls(part).into_iter().chain([other]);
                    let into = to
                        .into_iter()
                        .find(|k| {
                            t.attempt(|t| t.join(&now, part, Some(*k), Joint::Door, None))
                                .is_ok()
                        })
                        .ok_or("no wall of the new room has a place for a door")?;
                    let whom = now.regions[into].label();
                    let into = if into == other {
                        ", with a door between them".to_owned()
                    } else {
                        format!(", with a door to {whom}")
                    };
                    done.push_str(&into);
                }
            }
            answer.insert("done".into(), json!(done));
            answer.insert("wall".into(), json!(wall.to_string()));
            answer.insert("new_room".into(), json!(placed.id.to_string()));
            let mut notes = t.refit(storey, &before)?;
            let furnished =
                !spatial::children(&t.workspace.snapshot(), types::COMPONENT, storey).is_empty();
            if furnished {
                notes.extend(t.furnish_room(storey, placed.id, ask.use_).err());
            }
            if !notes.is_empty() {
                answer.insert("also".into(), json!(notes));
            }
            Ok(answer)
        })
    }

    /// The ends of a wall across the region at `line` along `n`, moved a little when a door or a
    /// window is there, and whether it was moved.
    fn partition_line(
        &self,
        layout: &Layout,
        at: usize,
        n: P,
        line: f64,
        half: f64,
    ) -> Result<(bool, [P; 2]), String> {
        let region = &layout.regions[at];
        let obstacles = self.obstacles(layout.storey);
        let mut reason = "the room has another shape there; choose another side".to_owned();
        let steps = (0..=16).flat_map(|k| [f64::from(k) * 0.05, f64::from(k) * -0.05]);
        for step in steps {
            let line = line + step;
            let hits: Vec<&Edge> = region
                .edges
                .iter()
                .filter(|e| (dot(e.a, n) - line) * (dot(e.b, n) - line) < 0.0)
                .collect();
            let [a, b] = hits.as_slice() else { continue };
            let mut ends = [[0.0; 2]; 2];
            let mut free = true;
            for (end, edge) in ends.iter_mut().zip([a, b]) {
                let wall = layout
                    .wall(edge.wall)
                    .filter(|w| !w.is_arc())
                    .ok_or("a side of the room there is no straight wall")?;
                let d = sub(wall.end, wall.start);
                let k = (line - dot(wall.start, n)) / dot(d, n);
                *end = plus(wall.start, d, k);
                let t = k * length(d);
                if let Some(h) = layout.hosted.iter().find(|h| {
                    h.wall == edge.wall
                        && (h.item.distance - t).abs() < h.item.width / 2.0 + half + 0.05
                }) {
                    free = false;
                    reason = format!("{} is where the wall would meet the side", h.name);
                }
            }
            let u = [-n[1], n[0]];
            let across = extents(&ends, [0.0; 2], u, n)[0];
            if let Some(o) = obstacles.iter().find(|o| {
                let [(l, r), (near, far)] = extents(&o.points, [0.0; 2], u, n);
                l - half < across.1
                    && across.0 < r + half
                    && near - half < line
                    && line < far + half
            }) {
                return Err(o.refusal());
            }
            if free {
                return Ok((step.abs() > 1e-9, ends));
            }
        }
        Err(reason)
    }

    pub(super) fn merge_rooms(&mut self, input: &Value) -> Answer {
        let ask: MergeRooms = read(input)?;
        let (id, storey) = self.room(&ask.room, ask.storey.as_deref())?;
        let (other, there) = self.room(&ask.with, ask.storey.as_deref())?;
        if storey != there || id == other {
            return Err("the two must be different rooms on one storey".to_owned());
        }
        self.edit(|t| {
            let layout = t.layout(storey);
            let (a, b) = (layout.of_room(id)?, layout.of_room(other)?);
            let home = |k: usize| layout.regions[k].room.as_ref().and_then(|r| r.home.clone());
            if home(a) != home(b) && !t.across_dwellings {
                return Err(format!(
                    "{} is not of the same dwelling, and the two become one only with \
                     `from_neighbor_dwelling`",
                    layout.regions[b].label()
                ));
            }
            let opened = t.open_between(&layout, a, b)?;
            let gone = layout.regions[b].label();
            t.erase(vec![other])?;
            if let Some(name) = &ask.name {
                t.set(&[id], "name", json!(name))?;
            }
            let now = t.layout(storey);
            now.of_room(id)?;
            let mut answer = Map::new();
            answer.insert(
                "done".into(),
                json!(format!(
                    "{gone} is now part of {}; {} m of wall were taken away",
                    t.name_of(id),
                    round(opened)
                )),
            );
            Ok(answer)
        })
    }

    pub(super) fn change_room(&mut self, input: &Value) -> Answer {
        let ask: ChangeRoom = read(input)?;
        if ask.use_.is_none() && ask.name.is_none() && ask.number.is_none() {
            return Err("give a use, a name or a number".to_owned());
        }
        let (id, storey) = self.room(&ask.room, ask.storey.as_deref())?;
        self.edit(|t| {
            let old = t.name_of(id);
            let was = uses::of_name(&old);
            let name = ask
                .name
                .clone()
                .or(ask.use_.map(|u| uses::name(u, t.turkish()).to_owned()));
            if let Some(name) = name {
                t.set(&[id], "name", json!(name))?;
            }
            if let Some(number) = &ask.number {
                t.set(&[id], "number", json!(number))?;
            }
            let mut answer = Map::new();
            answer.insert(
                "done".into(),
                json!(format!("{old} is now {}", t.name_of(id))),
            );
            let furnished =
                !spatial::children(&t.workspace.snapshot(), types::COMPONENT, storey).is_empty();
            let use_ = ask
                .use_
                .or_else(|| ask.name.as_deref().and_then(uses::of_name));
            let other = ask.use_.is_some() || ask.name.is_some() && use_ != was;
            let bare = use_.is_some_and(|u| !crate::furniture::has_furniture(u));
            if other && bare && !ask.keep_furniture {
                let (layout, before) = (t.layout(storey), t.contents(storey));
                t.empty(&layout.regions[layout.of_room(id)?], &before)?;
            } else if other
                && furnished
                && !ask.keep_furniture
                && let Err(reason) = t.attempt(|t| t.furnish_room(storey, id, use_))
            {
                let note = format!("the furniture stays: {reason}");
                answer.insert("also".into(), json!([note]));
            }
            Ok(answer)
        })
    }

    pub(super) fn connect_rooms(&mut self, input: &Value) -> Answer {
        let ask: ConnectRooms = read(input)?;
        let (id, storey) = self.room(&ask.room, ask.storey.as_deref())?;
        let outside = ["outside", "dışarı", "dış"]
            .iter()
            .any(|w| archbuilder_model::names::same(w, &ask.with));
        let other = if outside {
            None
        } else {
            Some(self.room(&ask.with, ask.storey.as_deref())?)
        };
        if other.is_some_and(|(o, s)| s != storey || o == id) {
            return Err("the two must be different rooms on one storey".to_owned());
        }
        self.edit(|t| {
            let before = t.contents(storey);
            let layout = t.layout(storey);
            let a = layout.of_room(id)?;
            let b = other.map(|(o, _)| layout.of_room(o)).transpose()?;
            let made = t.join(&layout, a, b, ask.kind, ask.width)?;
            let notes = t.refit(storey, &before)?;
            let mut answer = Map::new();
            answer.insert(
                "done".into(),
                json!(format!(
                    "{} joins {} and {}",
                    t.name_of(made),
                    layout.regions[a].label(),
                    b.map_or_else(|| "the outside".to_owned(), |b| layout.regions[b].label())
                )),
            );
            answer.insert("opening".into(), json!(made.to_string()));
            if !notes.is_empty() {
                answer.insert("also".into(), json!(notes));
            }
            Ok(answer)
        })
    }

    /// Makes a door or an opening of a width between two regions.
    pub(super) fn hang(
        &mut self,
        layout: &Layout,
        a: usize,
        b: Option<usize>,
        opening: bool,
        width: f64,
    ) -> Result<ObjectId, String> {
        let kind = if opening { Joint::Opening } else { Joint::Door };
        self.join(layout, a, b, kind, Some(width))
    }

    /// Makes a door from the region `a` to `b`, or to the outside.
    fn join(
        &mut self,
        layout: &Layout,
        a: usize,
        b: Option<usize>,
        kind: Joint,
        width: Option<f64>,
    ) -> Result<ObjectId, String> {
        let region = &layout.regions[a];
        let width = width.unwrap_or(match kind {
            Joint::Door => DOOR_WIDTH,
            Joint::DoubleDoor | Joint::SlidingDoor => 1.6,
            Joint::Opening => 1.2,
        });
        // The places between the doors and windows of the wall between the two, and not at a stair.
        let obstacles = self.obstacles(layout.storey);
        let mut best: Option<(f64, &Edge, f64)> = None;
        let mut widest = 0.0_f64;
        for edge in &region.edges {
            let Some(wall) = layout.wall(edge.wall).filter(|w| !w.is_arc()) else {
                continue;
            };
            let d = edge.direction();
            for Across { span, .. } in layout.across(a, edge).into_iter().filter(|x| x.region == b)
            {
                let mut taken: Vec<(f64, f64)> = layout
                    .hosted
                    .iter()
                    .filter(|h| h.wall == edge.wall)
                    .map(|h| {
                        let t = dot(sub(h.at, edge.a), d);
                        (t - h.item.width / 2.0, t + h.item.width / 2.0)
                    })
                    .collect();
                for o in obstacles.iter().filter(|o| o.solid) {
                    let [(l, r), (near, far)] = extents(&o.points, edge.a, d, edge.outward());
                    if near < FRONT + wall.thickness && far > -FRONT {
                        taken.push((l, r));
                    }
                }
                taken.push((span.1, span.1));
                taken.sort_by(|x, y| x.0.total_cmp(&y.0));
                let mut from = span.0;
                for (low, high) in taken {
                    let gap = low.min(span.1) - from;
                    widest = widest.max(gap - 2.0 * JAMB);
                    if gap + 1e-9 >= width + 2.0 * JAMB && best.is_none_or(|(g, ..)| gap > g) {
                        // Near a corner a door leaves the rest of the wall free.
                        let t = if gap > 3.0 * width {
                            from + JAMB + width / 2.0
                        } else {
                            from + gap / 2.0
                        };
                        best = Some((gap, edge, wall.distance_of(plus(edge.a, d, t))));
                    }
                    from = from.max(high);
                }
            }
        }
        let Some((_, edge, distance)) = best else {
            let whom = b.map_or_else(|| "the outside".to_owned(), |b| layout.regions[b].label());
            return Err(if widest > 0.0 {
                format!(
                    "the wall between {} and {whom} has room for a width of {} m at most",
                    region.label(),
                    round(widest)
                )
            } else {
                format!("{} and {whom} have no wall in common", region.label())
            });
        };
        let mut params = json!({
            "wall": edge.wall.to_string(), "distance": distance, "width": width, "height": 2.1,
        });
        let operation = match kind {
            Joint::Door => Some("single_swing"),
            Joint::DoubleDoor => Some("double_swing"),
            Joint::SlidingDoor => Some("sliding"),
            Joint::Opening => None,
        };
        let Some(operation) = operation else {
            return id_of(&self.act("archbuilder.opening.place", params)?, "insert");
        };
        params["operation"] = json!(operation);
        // The leaf opens into the room.
        let wall = layout.wall(edge.wall).ok_or("the wall is gone")?;
        let left = dot(edge.direction(), sub(wall.end, wall.start)) > 0.0;
        params["flip_facing"] = json!(!left);
        id_of(&self.act("archbuilder.door.place", params)?, "insert")
    }
}

/// Half the thickness of the partition a new wall gets.
fn partition_half(toolbox: &Toolbox<'_>) -> f64 {
    let snapshot = toolbox.workspace.snapshot();
    Catalog::read(&snapshot)
        .get("wall.partition")
        .and_then(|id| spatial::get(&snapshot, id))
        .and_then(|o| archbuilder_model::element_type::WallType::from_values(&o.values))
        .map_or(0.1, |t| t.layers.total())
        / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_of_an_l_beyond_a_line_has_its_area() {
        let l = [
            [0.0, 0.0],
            [6.0, 0.0],
            [6.0, 2.0],
            [2.0, 2.0],
            [2.0, 5.0],
            [0.0, 5.0],
        ];
        assert!((cut_area(&l, [1.0, 0.0], 2.0) - 8.0).abs() < 1e-9);
        assert!((cut_area(&l, [0.0, 1.0], 1.0) - 12.0).abs() < 1e-9);
        assert!((cut_area(&l, [0.0, 1.0], 3.0) - 4.0).abs() < 1e-9);
    }
}
