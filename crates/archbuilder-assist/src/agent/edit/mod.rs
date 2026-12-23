//! Tools that change a standing building in terms of architecture: rooms, walls, openings,
//! storeys, the roof and the outline. They read the geometry from the document, so they work on
//! generated and on drawn buildings, and change it with ordinary commands through the workspace:
//! reach, protection, the proposal and undo stay as they are. An edit that fails half way, or
//! that would bring a new error into the model, is taken back.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_command::Invocation;
use arc_doc::Snapshot;
use archbuilder_model::{room, spatial, types};
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::Answer;
use super::texts;
use super::tools::{Toolbox, problems};
use crate::Rules;
use crate::plan::Use;
use crate::provider::Tool;

pub(super) mod ask;
mod balcony;
mod devices;
mod facts;
mod furnish;
mod grow;
mod layout;
mod openings;
mod orphans;
pub(super) mod outbuilding;
mod outline;
mod pieces;
mod plan;
pub(super) mod plot;
mod roof;
mod rooms;
mod shops;
mod slide;
mod stairs;
mod storeys;
mod swap;
pub(super) mod uses;
mod walls;
mod ways;

pub(super) use furnish::standing;
use layout::{Layout, P};

/// The rooms whose change an answer lists.
const LISTED: usize = 40;

/// The tools of this module, in order.
pub(super) fn tools() -> Vec<Tool> {
    [
        plan::tools(),
        rooms::tools(),
        shops::tools(),
        walls::tools(),
        openings::tools(),
        storeys::tools(),
        roof::tools(),
        balcony::tools(),
        outbuilding::tools(),
        stairs::tools(),
        outline::tools(),
        furnish::tools(),
        pieces::tools(),
    ]
    .concat()
}

/// A number for an answer.
fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn id_of(value: &Value, field: &str) -> Result<ObjectId, String> {
    value[field]
        .as_str()
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| format!("the command gave no {field}"))
}

/// A room before or after an edit.
#[derive(Debug, Clone)]
struct Size {
    label: String,
    name: String,
    area: f64,
    /// The smaller side of the rectangle around it.
    width: f64,
    storey: ObjectId,
    home: Option<String>,
}

/// What an answer says about a room.
#[derive(Serialize)]
struct Changed {
    room: String,
    /// The dwelling, or the department.
    #[serde(skip_serializing_if = "Option::is_none")]
    dwelling: Option<String>,
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    area_before: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    area_after: Option<f64>,
}

/// The name and the number of a room.
fn label(room: &room::Room) -> String {
    match &room.number {
        Some(number) => format!("{} {number}", room.name),
        None => room.name.clone(),
    }
}

/// The rooms no door leads to from inside the building, on storeys with more than one room.
/// With `shops`, the shops that have no door to the outside.
fn shut(
    snapshot: &Snapshot,
    storeys: &BTreeSet<ObjectId>,
    shops: bool,
) -> BTreeMap<ObjectId, String> {
    let mut out = BTreeMap::new();
    for storey in storeys {
        let layout = Layout::read(snapshot, *storey);
        for (at, region) in layout.regions.iter().enumerate() {
            if let Some(room) = &region.room
                && layout.regions.len() > 1
                && (uses::of_name(&room.name) == Some(Use::Shop)) == shops
                && (shops || !layout.joined(at))
                && !entrance(&layout, at, &room.name)
            {
                out.insert(room.id, room.label.clone());
            }
        }
    }
    out
}

/// Whether a room is one people enter from outside, and has a door for it.
fn entrance(layout: &Layout, at: usize, name: &str) -> bool {
    let way_in = matches!(
        uses::of_name(name),
        Some(Use::Stair | Use::Hall | Use::Corridor | Use::Lobby | Use::Shop)
    );
    way_in
        && layout.hosted.iter().any(|h| {
            let site = openings::site(layout, h);
            h.kind == "door" && site.facade.is_some() && site.rooms.contains(&at)
        })
}

/// The enclosed rooms of the document by identifier.
fn sizes(snapshot: &Snapshot) -> BTreeMap<ObjectId, Size> {
    let mut out = BTreeMap::new();
    for storey in spatial::objects(snapshot, types::STOREY) {
        for entry in room::of_storey(snapshot, storey.id) {
            let [x, y] = layout::size(&entry.footprint.polygon);
            out.insert(
                entry.id,
                Size {
                    label: label(&entry.room),
                    name: entry.room.name.clone(),
                    area: room::net_area(snapshot, &entry).unwrap_or(0.0),
                    width: x.min(y),
                    storey: storey.id,
                    home: entry.room.department.clone(),
                },
            );
        }
    }
    out
}

impl Toolbox<'_> {
    /// Runs the tool `name` when it is one of this module.
    pub(super) fn edit_tool(&mut self, name: &str, input: &Value) -> Option<Answer> {
        let input = match self.expand(input.clone()) {
            Ok(input) => input,
            Err(reason) => return Some(Err(reason)),
        };
        let input = &input;
        self.across_dwellings = input["from_neighbor_dwelling"] == json!(true);
        self.keep = match self.kept(input) {
            Ok(kept) => kept,
            Err(reason) => return Some(Err(reason)),
        };
        Some(match name {
            "storey_plan" => self.storey_plan(input),
            "resize_room" => self.resize_room(input),
            "split_room" => self.split_room(input),
            "merge_rooms" => self.merge_rooms(input),
            "change_room" => self.change_room(input),
            "convert_to_shops" => self.convert_to_shops(input),
            "connect_rooms" => self.connect_rooms(input),
            "move_wall" => self.move_wall(input),
            "change_walls" => self.change_walls(input),
            "edit_openings" => self.edit_openings(input),
            "add_storey" => {
                let answer = self.add_storey(input);
                self.with_facts(answer)
            }
            "remove_storey" => {
                let answer = self.remove_storey(input);
                self.with_facts(answer)
            }
            "set_storey_height" => self.set_storey_height(input),
            "replace_roof" => self.replace_roof(input),
            "add_balcony" => self.add_balcony(input),
            "change_balcony" => self.change_balcony(input),
            "add_outbuilding" => self.add_outbuilding(input),
            "change_outbuilding" => self.change_outbuilding(input),
            "edit_stairs" => self.edit_stairs(input),
            "extend_building" => {
                let answer = self.extend_building(input);
                self.with_facts(answer)
            }
            "furnish_rooms" => self.furnish_rooms(input),
            "edit_furniture" => self.edit_furniture(input),
            _ => return None,
        })
    }

    /// Runs a command of an edit.
    fn act(&mut self, command: &str, mut params: Value) -> Result<Value, String> {
        let key = match command {
            "archbuilder.door.place" => types::DOOR,
            "archbuilder.window.place" => types::WINDOW,
            _ => return self.act_on(command, params, Vec::new()),
        };
        // It gets the next mark of its storey.
        if params.get("name").is_none()
            && let Ok(wall) = id_of(&params, "wall")
            && let Some(mark) = orphans::next_mark(&self.workspace.snapshot(), wall, key)
        {
            params["name"] = json!(mark);
        }
        self.act_on(command, params, Vec::new())
    }

    /// Runs a command that works on `selection`.
    fn act_on(
        &mut self,
        command: &str,
        params: Value,
        selection: Vec<ObjectId>,
    ) -> Result<Value, String> {
        let invocation = Invocation {
            selection,
            cancel: self.cancel.clone(),
            ..Invocation::new(command, params)
        };
        self.workspace
            .run(self.registry, &self.session, &self.reach, invocation)
            .map(|(value, _, _)| value)
            .map_err(|e| texts::explain(&e))
    }

    /// Deletes objects.
    fn erase(&mut self, objects: Vec<ObjectId>) -> Result<(), String> {
        if objects.is_empty() {
            return Ok(());
        }
        self.act_on("archbuilder.object.delete", json!({}), objects)
            .map(|_| ())
    }

    /// Takes back everything after the first `count` calls.
    pub(super) fn back_to(&mut self, count: usize) -> Result<(), String> {
        while self.workspace.calls.len() > count {
            self.workspace.take_back().map_err(|e| texts::explain(&e))?;
        }
        Ok(())
    }

    /// Runs `work`; when it fails, what it did so far is taken back.
    pub(super) fn attempt<T>(
        &mut self,
        work: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        let before = self.workspace.calls.len();
        let done = work(self);
        if done.is_err() {
            self.back_to(before)?;
        }
        done
    }

    /// An edit as the model asks for it: `work` changes the copy and says what it did. The answer
    /// gets the rooms that changed, and the problems that were not there before. An edit that
    /// would bring a new error is taken back and refused.
    fn edit(
        &mut self,
        work: impl FnOnce(&mut Self) -> Result<Map<String, Value>, String>,
    ) -> Answer {
        let base = self.workspace.snapshot();
        let calls = self.workspace.calls.len();
        let mut old = sizes(&base);
        let mut answer = self.attempt(|t| {
            let mut answer = work(t)?;
            let mut notes = t.devices_follow(&base)?;
            notes.extend(t.all_ways_kept(&base)?);
            if !notes.is_empty() {
                match answer.get_mut("also").and_then(Value::as_array_mut) {
                    Some(also) => also.extend(notes.into_iter().map(Value::from)),
                    None => _ = answer.insert("also".into(), json!(notes)),
                }
            }
            t.tag_new(&base)?;
            t.loose_dimensions(&base)?;
            t.whole_chains(&base)?;
            let dropped = t.drop_orphans(&base);
            if dropped > 0 {
                answer.insert(
                    "tags_and_dimensions_without_an_element".into(),
                    json!(dropped),
                );
            }
            let found = problems(&base, &t.workspace.snapshot());
            if found["new_errors"].as_u64().unwrap_or(0) > 0 {
                let first = new_problems(&found, true);
                return Err(format!("not done, the model would get new errors: {first}"));
            }
            let now = sizes(&t.workspace.snapshot());
            let open = |(id, was): (&ObjectId, &Size)| {
                was.area > 0.0 && now.get(id).is_some_and(|n| n.area <= 0.0)
            };
            if let Some((_, room)) = old.iter().find(|r| open(*r)) {
                return Err(format!(
                    "not done, the walls of {} would no longer close",
                    room.label
                ));
            }
            Ok(answer)
        })?;
        let furniture = self.furnished(&base);
        if !furniture.is_empty() {
            answer.insert("furniture".into(), json!(furniture));
        }
        let after = self.workspace.snapshot();
        let mut new = sizes(&after);
        // The rooms of a storey that is new or gone say nothing by themselves.
        old.retain(|_, s| spatial::get(&after, s.storey).is_some());
        new.retain(|_, s| spatial::get(&base, s.storey).is_some());
        let (rooms, small) = self.compare(&old, &new);
        if !rooms.is_empty() {
            if rooms.len() > LISTED {
                answer.insert("rooms_not_listed".into(), json!(rooms.len() - LISTED));
            }
            answer.insert(
                "rooms".into(),
                json!(rooms.into_iter().take(LISTED).collect::<Vec<_>>()),
            );
        }
        if !small.is_empty() {
            answer.insert("below_the_usual_minimum".into(), json!(small));
        }
        let storeys: BTreeSet<ObjectId> = old.values().map(|s| s.storey).collect();
        for (key, shops) in [
            ("rooms_without_a_door_now", false),
            ("shops_without_an_entrance_from_outside_now", true),
        ] {
            let before = shut(&base, &storeys, shops);
            let closed: Vec<String> = shut(&after, &storeys, shops)
                .into_iter()
                .filter(|(id, _)| !before.contains_key(id))
                .map(|(_, label)| label)
                .collect();
            if !closed.is_empty() {
                answer.insert(key.into(), json!(closed));
            }
        }
        let found = problems(&base, &after);
        if found["new"].as_u64().unwrap_or(0) > 0 {
            answer.insert("new_warnings".into(), new_problems(&found, false));
        }
        self.redraw(&base, &mut answer);
        answer.insert(
            "commands".into(),
            json!(self.workspace.calls.len().saturating_sub(calls)),
        );
        Ok(Value::Object(answer))
    }

    /// The rooms whose size changed, and those that are now smaller than the rule set wants.
    fn compare(
        &self,
        old: &BTreeMap<ObjectId, Size>,
        new: &BTreeMap<ObjectId, Size>,
    ) -> (Vec<Changed>, Vec<String>) {
        let (mut rooms, mut small) = (Vec::new(), Vec::new());
        let rules = Rules::named(if self.turkish() { "tr" } else { "default" }).ok();
        let ids: BTreeSet<&ObjectId> = old.keys().chain(new.keys()).collect();
        for id in ids {
            let (before, after) = (old.get(id), new.get(id));
            if let (Some(a), Some(b)) = (before, after)
                && (a.area - b.area).abs() < 0.005
            {
                continue;
            }
            let Some(shown) = after.or(before) else {
                continue;
            };
            rooms.push(Changed {
                room: shown.label.clone(),
                dwelling: shown.home.clone(),
                id: id.to_string(),
                area_before: before.map(|s| round(s.area)),
                area_after: after.map(|s| round(s.area)),
            });
            let Some((rules, size)) = rules.as_ref().zip(after) else {
                continue;
            };
            let Some(key) = uses::of_name(&size.name).and_then(uses::rule_key) else {
                continue;
            };
            let area = rules.num(&format!("room.{key}.min_area"));
            let width = rules.num(&format!("room.{key}.min_width"));
            // Only what this edit made worse.
            let worse = |f: fn(&Size) -> f64| before.is_none_or(|b| f(b) > f(size) + 1e-6);
            if size.area + 0.005 < area && worse(|s| s.area) {
                small.push(format!(
                    "{} has {} m², {area} m² are usual at least",
                    size.label,
                    round(size.area)
                ));
            }
            if size.width + 0.005 < width && worse(|s| s.width) {
                small.push(format!(
                    "{} is {} m wide, {width} m are usual at least",
                    size.label,
                    round(size.width)
                ));
            }
        }
        (rooms, small)
    }

    fn turkish(&self) -> bool {
        // As the rooms are named; the person can ask in another language.
        let snapshot = self.workspace.snapshot();
        let names = spatial::objects(&snapshot, types::ROOM);
        names
            .iter()
            .filter_map(|o| types::text(&o.values, 0))
            .find_map(|name| {
                let use_ = uses::of_name(name)?;
                let is = |turkish| name.starts_with(uses::name(use_, turkish));
                (is(true) != is(false)).then(|| is(true))
            })
            .unwrap_or_else(|| self.language.starts_with("tr"))
    }

    /// The rooms and walls of a storey as they are now.
    fn layout(&self, storey: ObjectId) -> Layout {
        Layout::read(&self.workspace.snapshot(), storey)
    }

    /// The storey `wanted` by identifier or name; the only one with rooms or walls when absent.
    fn storey(&self, wanted: Option<&str>) -> Result<ObjectId, String> {
        let snapshot = self.workspace.snapshot();
        if let Some(wanted) = wanted {
            return super::query::storey_named(&snapshot, wanted.trim());
        }
        let storeys = spatial::objects(&snapshot, types::STOREY);
        let used: Vec<_> = storeys
            .iter()
            .filter(|s| !spatial::children(&snapshot, types::ROOM, s.id).is_empty())
            .collect();
        match (used.as_slice(), storeys.as_slice()) {
            ([one], _) => Ok(one.id),
            ([], [one]) => Ok(one.id),
            _ => Err(format!(
                "say which storey: {}",
                storeys
                    .iter()
                    .filter_map(|s| types::text(&s.values, 0))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// The objects of the kind `key` that `wanted` names: an identifier, a name, for a room also
    /// its number or both, or the name of an earlier answer.
    fn named(
        &self,
        key: &str,
        wanted: &str,
        storey: Option<ObjectId>,
    ) -> Result<Vec<ObjectId>, String> {
        let snapshot = self.workspace.snapshot();
        let wanted = wanted.trim();
        let kind = key.trim_start_matches("archbuilder.").replace('_', " ");
        if let Ok(list) = self.matches(wanted) {
            let list: Vec<ObjectId> = list
                .into_iter()
                .filter(|id| spatial::type_of(&snapshot, *id).as_deref() == Some(key))
                .collect();
            return if list.is_empty() {
                Err(format!("there is no {kind} in {wanted}"))
            } else {
                Ok(list)
            };
        }
        let on = |id: ObjectId| {
            storey.is_none_or(|s| super::query::storey_of(&snapshot, id).is_some_and(|o| o.id == s))
        };
        let all = spatial::objects(&snapshot, key);
        let same = archbuilder_model::names::same;
        let found: Vec<ObjectId> = all
            .iter()
            .filter(|o| {
                if o.id.to_string() == wanted {
                    return true;
                }
                let name = types::text(&o.values, 0).unwrap_or_default();
                let number = (key == types::ROOM)
                    .then(|| types::text(&o.values, types::room::NUMBER))
                    .flatten();
                (same(name, wanted)
                    || number
                        .is_some_and(|n| same(n, wanted) || same(&format!("{name} {n}"), wanted)))
                    && on(o.id)
            })
            .map(|o| o.id)
            .collect();
        if found.is_empty() {
            let mut names: Vec<String> = all
                .iter()
                .filter(|o| on(o.id))
                .map(|o| self.name_of(o.id))
                .collect();
            names.sort();
            names.dedup();
            names.truncate(60);
            return Err(format!(
                "there is no {kind} {wanted}; there are {}",
                names.join(", ")
            ));
        }
        Ok(found)
    }

    /// The rooms of `keep`: every room of a name.
    fn kept(&self, input: &Value) -> Result<Vec<ObjectId>, String> {
        let names: Vec<String> = serde_json::from_value(input["keep"].clone()).unwrap_or_default();
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let rooms = self.rooms(&names, input["storey"].as_str())?;
        Ok(rooms.into_iter().map(|(id, _)| id).collect())
    }

    /// The one object `wanted` names.
    fn one(&self, key: &str, wanted: &str, storey: Option<ObjectId>) -> Result<ObjectId, String> {
        match self.named(key, wanted, storey)?.as_slice() {
            [one] => Ok(*one),
            many => {
                let snapshot = self.workspace.snapshot();
                let list: Vec<String> = many
                    .iter()
                    .take(20)
                    .map(|id| {
                        let storey = super::query::storey_of(&snapshot, *id);
                        let storey = storey
                            .as_ref()
                            .and_then(|s| types::text(&s.values, 0))
                            .unwrap_or_default()
                            .to_owned();
                        format!("{} on {storey} ({id})", self.name_of(*id))
                    })
                    .collect();
                Err(format!(
                    "{wanted} is not one object but {}: {}; give the storey, the number or the \
                     identifier",
                    many.len(),
                    list.join(", ")
                ))
            }
        }
    }

    /// The room `wanted` names, with its storey.
    fn room(&self, wanted: &str, storey: Option<&str>) -> Result<(ObjectId, ObjectId), String> {
        let storey = storey.map(|s| self.storey(Some(s))).transpose()?;
        let id = self.one(types::ROOM, wanted, storey)?;
        let snapshot = self.workspace.snapshot();
        let storey =
            super::query::storey_of(&snapshot, id).ok_or("the room stands on no storey")?;
        Ok((id, storey.id))
    }

    /// The rooms `wanted` names, each with its storey; every room of the storey, or of the
    /// document, when none is named.
    fn rooms(
        &self,
        wanted: &[String],
        storey: Option<&str>,
    ) -> Result<Vec<(ObjectId, ObjectId)>, String> {
        let snapshot = self.workspace.snapshot();
        let storey = storey.map(|s| self.storey(Some(s))).transpose()?;
        let mut found = Vec::new();
        for text in wanted {
            for id in self.named(types::ROOM, text, storey)? {
                if !found.contains(&id) {
                    found.push(id);
                }
            }
        }
        if wanted.is_empty() {
            found = spatial::objects(&snapshot, types::ROOM)
                .iter()
                .map(|o| o.id)
                .collect();
        }
        let list: Vec<(ObjectId, ObjectId)> = found
            .into_iter()
            .filter_map(|id| Some((id, super::query::storey_of(&snapshot, id)?.id)))
            .filter(|(_, s)| storey.is_none_or(|w| w == *s))
            .collect();
        if list.is_empty() {
            return Err("there are no such rooms".to_owned());
        }
        Ok(list)
    }

    /// The number after the highest one of the storey, when the document has it on no other
    /// storey.
    fn free_number(&self, storey: ObjectId) -> Option<String> {
        let snapshot = self.workspace.snapshot();
        let numbers = |list: &[std::sync::Arc<arc_doc::Object>]| -> Vec<String> {
            list.iter()
                .filter_map(|o| types::text(&o.values, types::room::NUMBER).map(str::to_owned))
                .collect()
        };
        let here = numbers(&spatial::children(&snapshot, types::ROOM, storey));
        let next = room::next_number(here.iter().map(String::as_str));
        let taken = numbers(&spatial::objects(&snapshot, types::ROOM));
        (!taken.contains(&next)).then_some(next)
    }

    /// The name of an object; of a room with its number.
    fn name_of(&self, id: ObjectId) -> String {
        let snapshot = self.workspace.snapshot();
        let Some(object) = spatial::get(&snapshot, id) else {
            return String::new();
        };
        if spatial::type_of(&snapshot, id).as_deref() == Some(types::ROOM)
            && let Some(room) = room::Room::from_values(&object.values)
        {
            return label(&room);
        }
        types::text(&object.values, 0)
            .unwrap_or_default()
            .to_owned()
    }

    /// Moves objects by `by`.
    fn shift(&mut self, objects: &[ObjectId], by: P) -> Result<(), String> {
        self.act(
            "archbuilder.modify.move",
            json!({ "objects": ids(objects), "displacement": by }),
        )
        .map(|_| ())
    }

    fn set(&mut self, objects: &[ObjectId], field: &str, value: Value) -> Result<(), String> {
        self.act(
            "archbuilder.property.set",
            json!({ "objects": ids(objects), "field": field, "value": value }),
        )
        .map(|_| ())
    }
}

fn ids(objects: &[ObjectId]) -> Vec<String> {
    objects.iter().map(ToString::to_string).collect()
}

/// The new ones of `found`, the answer of [`problems`]; only errors when `errors`.
fn new_problems(found: &Value, errors: bool) -> Value {
    found["problems"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["new"].as_u64().unwrap_or(0) > 0)
        .filter(|p| !errors || p["severity"] == "error")
        .map(|p| json!({ "problem": p["first"], "count": p["new"] }))
        .collect()
}
