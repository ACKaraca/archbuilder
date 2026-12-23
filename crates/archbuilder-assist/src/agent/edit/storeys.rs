//! Storeys: a copy of one on top or between, one taken out, another height.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arc_base::ObjectId;
use arc_doc::Object;
use archbuilder_model::elevator::Elevator;
use archbuilder_model::roof::Roof;
use archbuilder_model::wall::Wall;
use archbuilder_model::{annotation, railing, room, spatial, stair, structural, types};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::layout::{P, axis, bounds, inside, local, plus, sub, unit};
use super::roof::footprints;
use super::stairs::Kind;
use super::{id_of, ids, round, uses};
use crate::agent::Answer;
use crate::agent::query::stored_fields;
use crate::agent::tools::{Toolbox, read, tool};
use crate::complete::{services, site};
use crate::outside;
use crate::plan::Use;
use crate::provider::Tool;

/// Heights this close are the same.
const SAME: f64 = 0.02;
/// The heights a storey may get.
const HEIGHTS: std::ops::RangeInclusive<f64> = 2.2..=12.0;

/// Elements a copy of a storey does not take along: they go through storeys, belong to the top, or
/// follow others.
const NOT_COPIED: [&str; 9] = [
    types::ROOF,
    types::ROOF_EXTRUSION,
    types::STAIR,
    types::SHAFT,
    types::ELEVATOR,
    types::FOUNDATION,
    types::CONNECTION,
    types::REBAR,
    types::GROUP_INSTANCE,
];

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddStorey {
    /// The storey the new one is like, by name or identifier.
    copy_of: String,
    /// The storey the new one stands on; the highest one with rooms when absent, so that it goes
    /// on top, below the roof.
    #[serde(default)]
    above: Option<String>,
    /// How many; one when absent.
    #[serde(default)]
    #[schemars(range(min = 1, max = 20))]
    count: Option<usize>,
    /// The name; the next free one when absent. Only for one storey.
    #[serde(default)]
    name: Option<String>,
    /// The height from floor to floor in meters; that of the copied storey when absent.
    #[serde(default)]
    height: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveStorey {
    /// The storey, by name or identifier.
    storey: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetStoreyHeight {
    /// The storey, by name or identifier.
    storey: String,
    /// The height from floor to floor, in meters.
    height: f64,
}

pub(super) fn tools() -> Vec<Tool> {
    vec![
        tool::<AddStorey>(
            "add_storey",
            "Adds a storey that is a copy of another: walls, doors, windows, floors, rooms with \
             numbers of their own, furniture, columns and services; stairs and elevators go on to \
             it. It goes on top, below the roof, or above a storey you name; what is above moves \
             up.",
        ),
        tool::<RemoveStorey>(
            "remove_storey",
            "Removes a storey with everything on it; what is above comes down, stairs and \
             elevators follow. The lowest storey stays.",
        ),
        tool::<SetStoreyHeight>(
            "set_storey_height",
            "Gives a storey another height from floor to floor. Its walls, columns and stairs \
             follow, and what stands above moves.",
        ),
    ]
}

/// A storey of a building, from the lowest up.
#[derive(Debug, Clone)]
pub(super) struct Floor {
    pub(super) id: ObjectId,
    pub(super) name: String,
    pub(super) level: ObjectId,
    pub(super) elevation: f64,
    /// Whether it has rooms or walls that make rooms, not only the roof.
    pub(super) rooms: bool,
    /// Whether anything stands on it.
    pub(super) empty: bool,
}

/// `text` with the hundreds of its number replaced: 204 becomes 504, D204 becomes D504.
fn renumbered(text: &str, new: usize) -> Option<String> {
    let at = text.find(|c: char| c.is_ascii_digit())?;
    let (head, digits) = text.split_at(at);
    let number: usize = digits.parse().ok().filter(|_| digits.len() >= 3)?;
    Some(format!("{head}{new}{:02}", number % 100))
}

/// The name of a storey with a number in it: `Floor 2`, `2. kat`.
struct Counted {
    before: String,
    number: u32,
    after: String,
}

impl Counted {
    fn of(name: &str) -> Option<Self> {
        let from = name.find(|c: char| c.is_ascii_digit())?;
        let digits = &name[from..];
        let to = digits
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(digits.len());
        Some(Self {
            before: name[..from].to_owned(),
            number: digits[..to].parse().ok()?,
            after: digits[to..].to_owned(),
        })
    }

    fn with(&self, number: u32) -> String {
        format!("{}{number}{}", self.before, self.after)
    }
}

/// The hundreds of the number in `text`.
fn hundreds(text: &str) -> Option<usize> {
    let digits = &text[text.find(|c: char| c.is_ascii_digit())?..];
    (digits.len() >= 3).then(|| digits.parse::<usize>().ok().map(|n| n / 100))?
}

impl Toolbox<'_> {
    /// The storeys of a building from the lowest up.
    pub(super) fn stack(&self, building: ObjectId) -> Vec<Floor> {
        let snapshot = self.workspace.snapshot();
        let mut out: Vec<Floor> = spatial::children(&snapshot, types::STOREY, building)
            .iter()
            .filter_map(|s| {
                Some(Floor {
                    id: s.id,
                    name: types::text(&s.values, 0).unwrap_or_default().to_owned(),
                    level: spatial::level_of(&snapshot, s)?.id,
                    elevation: spatial::storey_elevation(&snapshot, s),
                    rooms: !spatial::children(&snapshot, types::ROOM, s.id).is_empty(),
                    empty: types::STOREY_ELEMENTS
                        .iter()
                        .all(|k| spatial::children(&snapshot, k, s.id).is_empty()),
                })
            })
            .collect();
        out.sort_by(|a, b| a.elevation.total_cmp(&b.elevation));
        // A drawn building without rooms: a storey with walls that go up most of it counts.
        if !out.iter().any(|f| f.rooms) {
            for floor in &mut out {
                floor.rooms = !spatial::walls(&snapshot, floor.id).is_empty();
            }
        }
        out
    }

    pub(super) fn building_of(&self, storey: ObjectId) -> Result<ObjectId, String> {
        spatial::get(&self.workspace.snapshot(), storey)
            .and_then(|s| s.header.owner)
            .ok_or_else(|| "the storey belongs to no building".to_owned())
    }

    /// The height of the storey `at` of the stack: to the next level, or that of its walls.
    pub(super) fn height_of(&self, stack: &[Floor], at: usize) -> f64 {
        match stack.get(at + 1) {
            Some(next) => next.elevation - stack[at].elevation,
            None => self
                .layout(stack[at].id)
                .walls
                .values()
                .map(|(_, w)| w.height)
                .max_by(f64::total_cmp)
                .unwrap_or(3.0),
        }
    }

    /// Moves every level at or above `from` by `by`.
    fn raise(&mut self, building: ObjectId, from: f64, by: f64) -> Result<(), String> {
        let mut levels: Vec<(ObjectId, f64)> =
            spatial::levels(&self.workspace.snapshot(), building)
                .iter()
                .filter_map(|l| Some((l.id, types::meters(&l.values, types::level::ELEVATION)?)))
                .filter(|(_, e)| *e > from - 0.001)
                .collect();
        // The one that moves into free space first.
        if by > 0.0 {
            levels.reverse();
        }
        for (level, elevation) in levels {
            self.act(
                "archbuilder.level.set_elevation",
                json!({ "level": level.to_string(), "elevation": elevation + by }),
            )?;
        }
        Ok(())
    }

    /// The elements of a storey of the kinds `keep` accepts.
    pub(super) fn elements(&self, storey: ObjectId, keep: impl Fn(&str) -> bool) -> Vec<ObjectId> {
        let snapshot = self.workspace.snapshot();
        types::STOREY_ELEMENTS
            .iter()
            .filter(|k| keep(k))
            .flat_map(|k| spatial::children(&snapshot, k, storey))
            .map(|o| o.id)
            .collect()
    }

    /// The roofs of the house on a storey. That of a garage, a veranda or a porch, which covers
    /// nothing of the storey `over` with rooms, stays with what it belongs to.
    pub(super) fn roofs(&self, storey: ObjectId, over: ObjectId) -> Vec<ObjectId> {
        let snapshot = self.workspace.snapshot();
        let (beside, house) = (outside::parts(&snapshot), footprints(self, over));
        let covers = |id: ObjectId| {
            let outline = spatial::get(&snapshot, id)
                .and_then(|o| Roof::from_values(&o.values))
                .and_then(|r| r.footprint_in(&snapshot))
                .and_then(|l| room::pole_of(&[l]));
            outline.is_none_or(|p| house.is_empty() || house.iter().any(|h| inside(h, p)))
        };
        let mut found = self.elements(storey, |k| k == types::ROOF || k == types::ROOF_EXTRUSION);
        found.retain(|id| !beside.contains(id) && covers(*id));
        found
    }

    /// The levels of a building with their heights, and the top of its highest storey.
    fn heights(&self, building: ObjectId) -> Vec<(Option<ObjectId>, f64)> {
        let stack = self.stack(building);
        let mut out: Vec<_> = spatial::levels(&self.workspace.snapshot(), building)
            .iter()
            .filter_map(|l| {
                let height = types::meters(&l.values, types::level::ELEVATION)?;
                Some((Some(l.id), height))
            })
            .collect();
        if let Some(last) = stack.last() {
            out.push((
                None,
                last.elevation + self.height_of(&stack, stack.len() - 1),
            ));
        }
        out.sort_by(|a, b| a.1.total_cmp(&b.1));
        out
    }

    /// Points of dimensions and height marks in sections and elevations that belong to no element
    /// move with the level below them, which was where `was` tells.
    fn marks_follow(
        &mut self,
        building: ObjectId,
        was: &[(Option<ObjectId>, f64)],
    ) -> Result<(), String> {
        let is: BTreeMap<_, _> = self.heights(building).into_iter().collect();
        let snapshot = self.workspace.snapshot();
        for view in spatial::children(&snapshot, types::MODEL_VIEW, building) {
            for entry in annotation::of_view(&snapshot, view.id) {
                let a = &entry.annotation;
                if !matches!(
                    a.kind,
                    annotation::Kind::Dimension | annotation::Kind::SpotElevation
                ) {
                    continue;
                }
                let free = a.anchors.iter().enumerate();
                for (index, anchor) in free.filter(|(_, p)| p.role == annotation::Role::Free) {
                    let [x, z] = anchor.at;
                    let by = was
                        .iter()
                        .rev()
                        .filter(|(_, old)| *old < z + 0.01)
                        .find_map(|(level, old)| Some(is.get(level)? - old));
                    let Some(by) = by.filter(|by| by.abs() > 1e-6) else {
                        continue;
                    };
                    let anchor = json!({ "role": "free", "at": [x, z + by] });
                    self.act(
                        "archbuilder.annotation.reattach",
                        json!({
                            "annotation": entry.id.to_string(), "index": index, "anchor": anchor,
                        }),
                    )?;
                }
            }
        }
        Ok(())
    }

    /// Elements of `storeys` that end at the level `from` end at `to` from now on.
    fn retarget(
        &mut self,
        storeys: &[ObjectId],
        from: ObjectId,
        to: ObjectId,
        keep: impl Fn(&str) -> bool,
    ) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let from = from.to_string();
        let found: Vec<ObjectId> = storeys
            .iter()
            .flat_map(|s| self.elements(*s, &keep))
            .filter(|id| {
                spatial::get(&snapshot, *id).is_some_and(|o| {
                    stored_fields(&snapshot, &o)
                        .get("top_level")
                        .is_some_and(|l| *l == from)
                })
            })
            .collect();
        self.end_at(&found, to)
    }

    /// The objects end at the level `to`. Each kind has its own field for it.
    fn end_at(&mut self, objects: &[ObjectId], to: ObjectId) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let mut groups: BTreeMap<(&str, String), (Value, Vec<ObjectId>)> = BTreeMap::new();
        for id in objects {
            let Some(object) = spatial::get(&snapshot, *id) else {
                continue;
            };
            let place = |levels: Vec<Arc<Object>>| {
                let at = levels.iter().position(|l| l.id == to);
                at.map(|k| json!(k + 1))
                    .ok_or("the level is not above the storey")
            };
            let storey = object.header.owner.and_then(|s| spatial::get(&snapshot, s));
            let storey = storey.ok_or("an element stands on no storey")?;
            let (field, value) = match spatial::type_of(&snapshot, *id).as_deref() {
                Some(types::WALL) => (
                    "top_constraint",
                    place(Wall::levels_above(&snapshot, &object))?,
                ),
                Some(types::STAIR) => (
                    "top_constraint",
                    place(archbuilder_model::room::levels_above(&snapshot, &storey))?,
                ),
                Some(types::SHAFT) => {
                    let building = storey.header.owner.ok_or("a storey has no building")?;
                    ("shaft_top", place(spatial::levels(&snapshot, building))?)
                }
                Some(types::COLUMN) => ("top_level", json!(to.to_string())),
                Some(types::ELEVATOR) => {
                    self.rebuild_elevator(&object, storey.id, to)?;
                    continue;
                }
                _ => continue,
            };
            groups
                .entry((field, value.to_string()))
                .or_insert_with(|| (value, Vec::new()))
                .1
                .push(*id);
        }
        for ((field, _), (value, objects)) in groups {
            self.set(&objects, field, value)?;
        }
        Ok(())
    }

    /// No command gives an elevator another top level, so it is made again.
    fn rebuild_elevator(
        &mut self,
        object: &Object,
        storey: ObjectId,
        top: ObjectId,
    ) -> Result<(), String> {
        let old = Elevator::from_values(&object.values).ok_or("an elevator cannot be read")?;
        self.erase(vec![object.id])?;
        self.act(
            "archbuilder.elevator.create",
            json!({
                "storey": storey.to_string(), "center": old.center, "direction": old.direction,
                "car_width": old.car[0], "car_depth": old.car[1], "clearance": old.clearance,
                "door_width": old.door_width, "pit": old.pit, "overrun": old.overrun,
                "top_level": top.to_string(), "name": types::text(&object.values, 0),
            }),
        )
        .map(|_| ())
    }

    /// Walls and columns of a storey that had its old height get the new one: they end at the
    /// level `next`, or are as high.
    fn fit_height(
        &mut self,
        storey: ObjectId,
        (old, new): (f64, f64),
        next: Option<ObjectId>,
    ) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        // A garage keeps its height.
        let beside = outside::parts(&snapshot);
        let full: Vec<ObjectId> = self
            .elements(storey, |k| k == types::WALL || k == types::COLUMN)
            .into_iter()
            .filter(|id| !beside.contains(id))
            .filter(|id| {
                spatial::get(&snapshot, *id).is_some_and(|o| {
                    let fields = stored_fields(&snapshot, &o);
                    let number = |k: &str| fields.get(k).and_then(Value::as_f64);
                    let top = number("height").map(|h| h + number("base_offset").unwrap_or(0.0));
                    fields.get("top_level").is_none() && top.is_some_and(|t| (t - old).abs() < SAME)
                })
            })
            .collect();
        if full.is_empty() {
            return Ok(());
        }
        match next {
            Some(level) => self.end_at(&full, level),
            None if (old - new).abs() < 1e-6 => Ok(()),
            None => {
                for id in full {
                    let base = spatial::get(&snapshot, id)
                        .and_then(|o| stored_fields(&snapshot, &o).get("base_offset")?.as_f64())
                        .unwrap_or(0.0);
                    self.set(&[id], "height", json!(new - base))?;
                }
                Ok(())
            }
        }
    }

    /// The outline of the stairs of a storey, and the railings that stand free in it.
    fn stairs_and_guards(
        &self,
        stairs_of: ObjectId,
        guards_of: ObjectId,
    ) -> (Vec<ObjectId>, Vec<ObjectId>) {
        let snapshot = self.workspace.snapshot();
        let stairs = spatial::children(&snapshot, types::STAIR, stairs_of);
        // Along the stair itself, which may stand at an angle.
        let spaces: Vec<(P, P, P)> = stairs
            .iter()
            .filter_map(|s| {
                let outline = stair::Placed::of(&snapshot, s)?.outline();
                let u = axis(&outline);
                let (low, high) = bounds(&outline.iter().map(|p| local(*p, u)).collect::<Vec<_>>());
                Some((u, low, high))
            })
            .collect();
        let guards = spatial::children(&snapshot, types::RAILING, guards_of)
            .iter()
            .filter(|r| {
                railing::Railing::from_values(&r.values).is_some_and(|r| {
                    r.host.is_none()
                        && !r.path.is_empty()
                        && spaces.iter().any(|(u, low, high)| {
                            r.path.iter().all(|p| {
                                let p = local([p.point[0], p.point[1]], *u);
                                (0..2).all(|i| p[i] > low[i] - 0.3 && p[i] < high[i] + 0.3)
                            })
                        })
                })
            })
            .map(|r| r.id)
            .collect();
        (stairs.iter().map(|s| s.id).collect(), guards)
    }

    fn paste(&mut self, objects: &[ObjectId], storey: ObjectId) -> Result<(), String> {
        if objects.is_empty() {
            return Ok(());
        }
        self.act(
            "archbuilder.clipboard.paste_to_storey",
            json!({ "objects": ids(objects), "storey": storey.to_string() }),
        )
        .map(|_| ())
    }

    pub(super) fn add_storey(&mut self, input: &Value) -> Answer {
        let ask: AddStorey = read(input)?;
        let source = self.storey(Some(&ask.copy_of))?;
        let building = self.building_of(source)?;
        let mut above = match &ask.above {
            Some(name) => self.storey(Some(name))?,
            None => {
                self.stack(building)
                    .iter()
                    .rev()
                    .find(|f| f.rooms)
                    .ok_or("the building has no storey with rooms")?
                    .id
            }
        };
        if self.building_of(above)? != building {
            return Err("both storeys must be of one building".to_owned());
        }
        if ask.height.is_some_and(|h| !HEIGHTS.contains(&h)) {
            return Err("a storey is between 2.2 and 12 m high".to_owned());
        }
        let count = ask.count.unwrap_or(1).clamp(1, 20);
        if count > 1 && ask.name.is_some() {
            return Err("a name fits one storey only".to_owned());
        }
        self.edit(|t| {
            let heights = t.heights(building);
            let mut made = Vec::new();
            let mut notes: BTreeSet<String> = BTreeSet::new();
            for _ in 0..count {
                let new =
                    t.copy_storey(building, source, above, ask.name.as_deref(), &mut notes)?;
                if let Some(height) = ask.height {
                    t.set_height(building, new, height)?;
                }
                above = new;
                made.push(new);
            }
            t.marks_follow(building, &heights)?;
            t.act("archbuilder.view.ensure_defaults", json!({}))?;
            let mut answer = Map::new();
            let from = t.name_of(source);
            let list: Vec<Value> = made
                .iter()
                .map(|id| json!({ "storey": t.name_of(*id), "id": id.to_string() }))
                .collect();
            let names: Vec<String> = made.iter().map(|id| t.name_of(*id)).collect();
            answer.insert(
                "done".into(),
                json!(format!("new, like {from}: {}", names.join(", "))),
            );
            answer.insert("new".into(), json!(list));
            answer.insert("storeys".into(), t.levels(building));
            let snapshot = t.workspace.snapshot();
            if spatial::objects(&snapshot, types::SHEET_VIEWPORT).is_empty() {
                notes.insert(
                    "the new plans have no dimensions, tags or sheets yet: `complete_project` \
                     with `drawings` makes them"
                        .to_owned(),
                );
            }
            let ways: Vec<String> = made
                .iter()
                .filter_map(|id| t.way_up(building, *id))
                .collect();
            answer.insert("also".into(), json!(ways));
            answer.insert("notes".into(), json!(notes));
            Ok(answer)
        })
    }

    /// How one gets up to `storey` by a stair, in words.
    fn way_up(&self, building: ObjectId, storey: ObjectId) -> Option<String> {
        let snapshot = self.workspace.snapshot();
        let stack = self.stack(building);
        let at = stack.iter().position(|f| f.id == storey)?;
        let (below, new) = (stack.get(at.checked_sub(1)?)?, &stack[at]);
        let room = |storey: ObjectId, p: P| {
            let layout = self.layout(storey);
            let region = layout.regions.iter().find(|r| inside(&r.polygon, p))?;
            Some(region.label())
        };
        spatial::children(&snapshot, types::STAIR, below.id)
            .iter()
            .find_map(|object| {
                let placed = stair::Placed::of(&snapshot, object)?;
                let layout = placed.layout.ok()?;
                if placed.top_level != Some(new.level) {
                    return None;
                }
                let first = layout.runs.first()?;
                let (end, way) = layout.arrival();
                Some(format!(
                    "the stair goes on up to {}: it starts on {} in {} and ends in {}",
                    new.name,
                    below.name,
                    room(below.id, plus(first.start, first.dir, -0.4))?,
                    room(new.id, plus(end, way, 0.4))?
                ))
            })
    }

    /// The storeys with their heights, for an answer.
    fn levels(&self, building: ObjectId) -> Value {
        self.stack(building)
            .iter()
            .map(|f| json!({ "storey": f.name, "elevation": round(f.elevation) }))
            .collect()
    }

    /// One copy of `source` on top of `above`.
    fn copy_storey(
        &mut self,
        building: ObjectId,
        source: ObjectId,
        above: ObjectId,
        name: Option<&str>,
        notes: &mut BTreeSet<String>,
    ) -> Result<ObjectId, String> {
        let stack = self.stack(building);
        let place = |id: ObjectId| stack.iter().position(|f| f.id == id);
        let (Some(from), Some(under)) = (place(source), place(above)) else {
            return Err("the storey has no level".to_owned());
        };
        let height = self.height_of(&stack, from);
        let next = stack.get(under + 1).cloned();
        let on_top = !stack[under + 1..].iter().any(|f| f.rooms);
        // An empty storey that waits above is the new one; else what is above makes room.
        let new = if let Some(next) = next.as_ref().filter(|n| n.empty) {
            let gap = height - self.height_of(&stack, under + 1);
            if let Some(beyond) = stack.get(under + 2)
                && gap.abs() > 1e-6
            {
                self.raise(building, beyond.elevation, gap)?;
            }
            if let Some(name) = name {
                self.rename_storey(next.id, next.level, name)?;
            }
            next.id
        } else {
            let elevation = stack[under].elevation + self.height_of(&stack, under);
            if next.is_some() {
                self.raise(building, elevation, height)?;
            }
            let name = name
                .map(str::to_owned)
                .or_else(|| self.number_storeys(&stack, under));
            let mut params = json!({ "building": building.to_string(), "elevation": elevation });
            if let Some(name) = name {
                params["name"] = json!(name);
            }
            let made = self.act("archbuilder.storey.add", params)?;
            let (new, level) = (id_of(&made, "storey")?, id_of(&made, "level")?);
            // What ended at the level above ends at the new one, which is where that was.
            if let Some(next) = &next {
                let below: Vec<ObjectId> = stack[..=under].iter().map(|f| f.id).collect();
                self.retarget(&below, next.level, level, |k| {
                    k != types::ELEVATOR && k != types::SHAFT
                })?;
            }
            new
        };
        let now = self.stack(building);
        let at = now
            .iter()
            .position(|f| f.id == new)
            .ok_or("the storey is gone")?;
        let beyond = now.get(at + 1).map(|f| f.level);
        let floors: Vec<ObjectId> = now.iter().map(|f| f.id).collect();
        // Elevators and shafts that ended at the storey below go on.
        self.retarget(&floors, stack[under].level, now[at].level, |k| {
            k == types::ELEVATOR || k == types::SHAFT
        })?;
        self.fill(source, new, (from == 0, notes))?;
        self.fit_height(new, (height, height), beyond)?;
        for step in services::circuits_like(&self.workspace.snapshot(), source, new) {
            self.act(&step.command, step.params)?;
        }
        if on_top {
            let roofs = self.roofs(above, above);
            self.paste(&roofs, new)?;
            self.erase(roofs)?;
        }
        self.join_by_stairs(&now, (from_of(&now, source), at), on_top, notes)?;
        Ok(new)
    }

    /// Stairs from the storey below to the storey `at`, and on from it when rooms are above.
    fn join_by_stairs(
        &mut self,
        now: &[Floor],
        (from, at): (usize, usize),
        on_top: bool,
        notes: &mut BTreeSet<String>,
    ) -> Result<(), String> {
        let (new, under) = (now[at].id, now[at - 1].id);
        let has = |t: &Self, s: ObjectId| {
            !spatial::children(&t.workspace.snapshot(), types::STAIR, s).is_empty()
        };
        let model = [at - 1, at.saturating_sub(2), from]
            .into_iter()
            .map(|k| now[k].id)
            .find(|s| has(self, *s));
        let Some(model) = model else {
            let building = self.building_of(new)?;
            match self.attempt(|t| t.first_stair(building, false)) {
                Ok(made) => {
                    let also = made.get("also").and_then(Value::as_array);
                    let told = made
                        .get("done")
                        .into_iter()
                        .chain(also.into_iter().flatten());
                    notes.extend(told.filter_map(Value::as_str).map(str::to_owned));
                }
                Err(_) => {
                    notes.insert(
                        "the building has no stair and no good place for one was found, so none leads to the new storey".to_owned(),
                    );
                }
            }
            return Ok(());
        };
        let (stairs, _) = self.stairs_and_guards(model, model);
        if !has(self, under) {
            self.paste(&stairs, under)?;
        }
        if on_top {
            // The railing at the end of the stair goes up with the end.
            let (_, guards) = self.stairs_and_guards(under, under);
            let (_, there) = self.stairs_and_guards(under, new);
            if there.is_empty() {
                self.paste(&guards, new)?;
            }
            self.erase(guards)?;
        } else if !has(self, new) {
            self.paste(&stairs, new)?;
            let (_, guards) = self.stairs_and_guards(new, new);
            self.erase(guards)?;
        }
        Ok(())
    }

    /// Copies what stands on `source` to the storey `new`, with numbers of its own.
    fn fill(
        &mut self,
        source: ObjectId,
        new: ObjectId,
        (ground, notes): (bool, &mut BTreeSet<String>),
    ) -> Result<(), String> {
        let mut beside = outside::parts(&self.workspace.snapshot());
        if ground {
            beside.extend(site::yard(&self.workspace.snapshot(), source));
        }
        let of_house = |t: &Self, keep: &dyn Fn(&str) -> bool| {
            let mut found = t.elements(source, keep);
            found.retain(|id| !beside.contains(id));
            found
        };
        let all = of_house(self, &|k| !NOT_COPIED.contains(&k));
        if all.is_empty() {
            return Err("there is nothing on that storey to copy".to_owned());
        }
        if self.attempt(|t| t.paste(&all, new)).is_err() {
            // Something cannot be copied: the building itself first, then kind by kind.
            let core = [types::WALL, types::FLOOR, types::ROOM, types::SEPARATION];
            let main = of_house(self, &|k| core.contains(&k));
            self.paste(&main, new)?;
            for kind in types::STOREY_ELEMENTS {
                if core.contains(&kind) || NOT_COPIED.contains(&kind) {
                    continue;
                }
                let some = of_house(self, &|k| k == kind);
                if self.attempt(|t| t.paste(&some, new)).is_err() {
                    let kind = kind.trim_start_matches("archbuilder.").replace('_', " ");
                    notes.insert(format!("{} of kind {kind} could not be copied", some.len()));
                }
            }
        }
        self.number_like(source, new)?;
        // The windows get the marks after those of the others.
        if ground && self.close_doors(new, None)? > 0 {
            notes.insert(
                "outer doors of the copied ground floor became windows, because there is no \
                     ground in front of them"
                    .to_owned(),
            );
        }
        notes.extend(self.one_kitchen(source, new)?);
        Ok(())
    }

    /// A house for one family has one kitchen and one living room: those of the copy become a
    /// study and a family room.
    fn one_kitchen(&mut self, source: ObjectId, new: ObjectId) -> Result<Option<String>, String> {
        let snapshot = self.workspace.snapshot();
        let stack = self.stack(self.building_of(new)?);
        let rooms = |storey: ObjectId| -> Vec<(ObjectId, Option<Use>)> {
            let all = room::of_storey(&snapshot, storey).into_iter();
            all.map(|r| (r.id, uses::of_name(&r.room.name))).collect()
        };
        let several = stack.iter().any(|f| {
            let homes = room::of_storey(&snapshot, f.id);
            homes.iter().any(|r| r.room.department.is_some())
                || rooms(f.id).iter().any(|r| r.1 == Some(Use::Corridor))
                || f.id != source
                    && f.id != new
                    && rooms(f.id).iter().any(|r| r.1 == Some(Use::Kitchen))
        });
        let copied = rooms(new);
        let only = |wanted: Use| {
            let mut found = copied.iter().filter(|r| r.1 == Some(wanted));
            found.next().filter(|_| found.next().is_none()).map(|r| r.0)
        };
        let (Some(kitchen), Some(living)) = (only(Use::Kitchen), only(Use::Living)) else {
            return Ok(None);
        };
        if several {
            return Ok(None);
        }
        let furnished = !spatial::children(&snapshot, types::COMPONENT, new).is_empty();
        let [study, family] = if self.turkish() {
            ["Çalışma odası", "Aile odası"]
        } else {
            ["Study", "Family room"]
        };
        let mut told = Vec::new();
        for (id, name, use_) in [(kitchen, study, Use::Office), (living, family, Use::Living)] {
            told.push(self.name_of(id));
            self.set(&[id], "name", json!(name))?;
            told.push(self.name_of(id));
            if furnished {
                // What stands there stays where nothing of the new use has a place.
                let _ = self.attempt(|t| t.furnish_room(new, id, Some(use_)));
            }
        }
        Ok(Some(format!(
            "the house keeps its one kitchen and living room: {} is now {}, and {} is now {}",
            told[0], told[1], told[2], told[3]
        )))
    }

    /// A window takes the place of each outer door of a storey, or of one room, that leads
    /// nowhere. Counts them.
    pub(super) fn close_doors(
        &mut self,
        storey: ObjectId,
        room: Option<ObjectId>,
    ) -> Result<usize, String> {
        let mut closed = 0;
        let layout = self.layout(storey);
        let snapshot = self.workspace.snapshot();
        let floors: Vec<Vec<P>> = spatial::children(&snapshot, types::FLOOR, storey)
            .iter()
            .filter_map(|f| {
                let floor = archbuilder_model::floor::Floor::from_values(&f.values)?;
                floor.boundary_in(&snapshot)?.loops.into_iter().next()
            })
            .collect();
        for hosted in layout.hosted.iter().filter(|h| h.kind == "door") {
            let site = super::openings::site(&layout, hosted);
            let (Some(_), Some(wall)) = (site.facade, layout.wall(hosted.wall)) else {
                continue;
            };
            if let Some(room) = room {
                let at = layout.of_room(room)?;
                if !layout.regions[at].edges.iter().any(|e| {
                    e.wall == hosted.wall
                        && layout
                            .along(e, (0.0, e.length()))
                            .iter()
                            .any(|h| h.id == hosted.id)
                }) {
                    continue;
                }
            }
            let Some(d) = unit(sub(wall.end, wall.start)) else {
                continue;
            };
            let reach = wall.thickness + 0.6;
            let stands = [reach, -reach].iter().all(|r| {
                let p = plus(hosted.at, [-d[1], d[0]], *r);
                floors.iter().any(|f| inside(f, p))
            });
            if stands {
                continue;
            }
            self.erase(vec![hosted.id])?;
            let window = json!({
                "wall": hosted.wall.to_string(), "distance": hosted.item.distance,
                "width": hosted.item.width.min(1.5), "height": 1.2, "sill": 0.9,
            });
            self.act("archbuilder.window.place", window)?;
            closed += 1;
        }
        Ok(closed)
    }

    /// The dwellings and shops of a copied storey count on from those of the building.
    fn count_homes(&mut self, new: ObjectId) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let stack = self.stack(self.building_of(new)?);
        let homes = |storey: ObjectId| {
            let rooms = room::of_storey(&snapshot, storey).into_iter();
            rooms.filter_map(|e| Some((e.id, e.room.name, e.room.department?)))
        };
        let split = |home: &str| -> Option<(String, usize)> {
            let word = home.trim_end_matches(|c: char| c.is_ascii_digit());
            Some((word.to_owned(), home[word.len()..].parse().ok()?))
        };
        let mut last: BTreeMap<String, usize> = BTreeMap::new();
        for floor in stack.iter().filter(|f| f.id != new) {
            for (word, number) in homes(floor.id).filter_map(|(.., home)| split(&home)) {
                let last = last.entry(word).or_default();
                *last = number.max(*last);
            }
        }
        let mut old: Vec<(String, usize)> = homes(new).filter_map(|h| split(&h.2)).collect();
        old.sort();
        old.dedup();
        for (word, number) in old {
            let Some(last) = last.get_mut(&word) else {
                continue;
            };
            *last += 1;
            let (was, now) = (format!("{word}{number}"), format!("{word}{last}"));
            for (id, name, _) in homes(new).filter(|(.., home)| *home == was) {
                self.set(&[id], "department", json!(now))?;
                // A shop is named like its place.
                if name == was {
                    self.set(&[id], "name", json!(now))?;
                }
            }
        }
        Ok(())
    }

    /// Numbers of rooms, doors, windows, columns and beams that start with the storey get the
    /// next free start.
    fn number_like(&mut self, source: ObjectId, new: ObjectId) -> Result<(), String> {
        self.count_homes(new)?;
        let snapshot = self.workspace.snapshot();
        let start = spatial::objects(&snapshot, types::ROOM)
            .iter()
            .filter(|o| o.header.owner != Some(new))
            .filter_map(|o| hundreds(types::text(&o.values, types::room::NUMBER)?))
            .max();
        let Some(start) = start.map(|s| s + 1) else {
            return Ok(());
        };
        let close = |a: P, b: P| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01;
        let place = |o: &Object| {
            archbuilder_model::room::Room::from_values(&o.values).map(|r| (r.point, r.number))
        };
        let old: Vec<_> = spatial::children(&snapshot, types::ROOM, source)
            .iter()
            .filter_map(|o| place(o))
            .collect();
        for object in spatial::children(&snapshot, types::ROOM, new) {
            let Some((point, _)) = place(&object) else {
                continue;
            };
            let number = old
                .iter()
                .find(|(p, _)| close(*p, point))
                .and_then(|(_, n)| renumbered(n.as_ref()?, start));
            if let Some(number) = number {
                self.set(&[object.id], "number", json!(number))?;
            }
        }
        let (before, after) = (self.layout(source), self.layout(new));
        for hosted in &after.hosted {
            let name = before
                .hosted
                .iter()
                .find(|h| h.kind == hosted.kind && close(h.at, hosted.at))
                .and_then(|h| renumbered(&h.name, start));
            if let Some(name) = name {
                self.set(&[hosted.id], "name", json!(name))?;
            }
        }
        for kind in [types::COLUMN, types::BEAM] {
            let named = |storey| -> Vec<(ObjectId, Vec<P>, String)> {
                let objects = spatial::children(&snapshot, kind, storey);
                let named = objects.iter().filter_map(|o| {
                    let name = types::text(&o.values, 0)?.to_owned();
                    Some((o.id, structural::anchors(kind, &o.values), name))
                });
                named.collect()
            };
            let marks = named(source);
            // The first of them has the number of the storey; a storey may have more than 99.
            let Some(old) = marks.iter().filter_map(|(.., n)| hundreds(n)).min() else {
                continue;
            };
            let old = old.to_string();
            for (id, at, _) in named(new) {
                let same =
                    |b: &[P]| at.len() == b.len() && at.iter().zip(b).all(|(a, b)| close(*a, *b));
                let mark = marks
                    .iter()
                    .find(|(_, b, _)| same(b))
                    .and_then(|(.., name)| {
                        let (head, digits) =
                            name.split_at(name.find(|c: char| c.is_ascii_digit())?);
                        let rest = digits.strip_prefix(&old).filter(|r| r.len() >= 2)?;
                        Some(format!("{head}{start}{rest}"))
                    });
                if let Some(mark) = mark {
                    self.set(&[id], "name", json!(mark))?;
                }
            }
        }
        Ok(())
    }

    fn rename_storey(
        &mut self,
        storey: ObjectId,
        level: ObjectId,
        name: &str,
    ) -> Result<(), String> {
        self.set(&[storey], "name", json!(name))?;
        self.set(&[level], "name", json!(name))
    }

    /// Where the storeys above are numbered ("Floor 2", "Floor 3"), they count on by one, and the
    /// name that is free then is that of the new storey.
    fn number_storeys(&mut self, stack: &[Floor], under: usize) -> Option<String> {
        let numbered: Vec<(&Floor, Counted)> = stack[under + 1..]
            .iter()
            .filter_map(|f| Some((f, Counted::of(&f.name)?)))
            .collect();
        let Some((_, first)) = numbered.first() else {
            let last = &stack[under].name;
            let name = match Counted::of(last) {
                Some(count) => count.with(count.number + 1),
                // The ground floor has no number; the storeys above it count from one.
                None if under == 0 && self.turkish() => {
                    let word = last.rsplit(' ').next().filter(|w| *w == "Kat");
                    format!("1. {}", word.unwrap_or("kat"))
                }
                None if under == 0 => "Floor 1".to_owned(),
                None => return None,
            };
            return stack.iter().all(|f| f.name != name).then_some(name);
        };
        if !numbered
            .iter()
            .all(|(_, c)| (&c.before, &c.after) == (&first.before, &first.after))
        {
            return None;
        }
        for (floor, count) in numbered.iter().rev() {
            self.rename_storey(floor.id, floor.level, &count.with(count.number + 1))
                .ok()?;
        }
        Some(first.with(first.number))
    }

    pub(super) fn remove_storey(&mut self, input: &Value) -> Answer {
        let ask: RemoveStorey = read(input)?;
        let id = self.storey(Some(&ask.storey))?;
        let building = self.building_of(id)?;
        let stack = self.stack(building);
        let at = stack
            .iter()
            .position(|f| f.id == id)
            .ok_or("the storey has no level")?;
        if at == 0 {
            return Err(
                "the lowest storey carries the building and stays; remove one above it".to_owned(),
            );
        }
        self.edit(|t| {
            let heights = t.heights(building);
            let gone = stack[at].clone();
            let below = stack[at - 1].clone();
            let height = t.height_of(&stack, at);
            let next = stack.get(at + 1).cloned();
            let top = !stack[at + 1..].iter().any(|f| f.rooms);
            let others: Vec<ObjectId> = stack.iter().filter(|f| f.id != id).map(|f| f.id).collect();
            let lifts = |k: &str| k == types::ELEVATOR || k == types::SHAFT;
            let carried = t.elements(id, lifts);
            if !carried.is_empty() {
                return Err(format!(
                    "{} starts on this storey and serves others",
                    t.name_of(carried[0])
                ));
            }
            // Elevators that ended here end at the next storey with rooms.
            let end = if top {
                below.level
            } else {
                next.as_ref().map_or(below.level, |n| n.level)
            };
            // One that has only the lowest storey left leads nowhere.
            let mut notes = Vec::new();
            if top && at == 1 {
                for lift in t.elements(below.id, |k| k == types::ELEVATOR) {
                    notes.push(t.remove_group(building, Kind::Elevator, &[lift])?["done"].clone());
                }
                t.erase(t.elements(below.id, |k| k == types::SHAFT))?;
            }
            t.retarget(&others, gone.level, end, lifts)?;
            let (stairs, _) = t.stairs_and_guards(below.id, below.id);
            if top {
                let roofs = t.roofs(id, id);
                t.paste(&roofs, below.id)?;
                // The railing at the end of the stair comes down to the new end.
                let (_, guards) = t.stairs_and_guards(below.id, id);
                t.paste(&guards, below.id)?;
                t.erase(stairs)?;
            } else if !stairs.is_empty()
                && let Some(next) = &next
            {
                t.end_at(&stairs, next.level)?;
            }
            if let Some(next) = &next {
                t.retarget(&others, gone.level, next.level, |k| !lifts(k))?;
            }
            let rooms = t.elements(id, |k| k == types::ROOM).len();
            t.erase(t.elements(id, |_| true))?;
            t.act(
                "archbuilder.storey.delete",
                json!({ "storey": id.to_string() }),
            )?;
            if let Some(next) = &next {
                t.raise(building, next.elevation, -height)?;
            }
            t.marks_follow(building, &heights)?;
            let mut answer = Map::new();
            answer.insert(
                "done".into(),
                json!(format!("{} is removed, with {rooms} rooms", gone.name)),
            );
            answer.insert("storeys".into(), t.levels(building));
            if !notes.is_empty() {
                answer.insert("also".into(), json!(notes));
            }
            Ok(answer)
        })
    }

    pub(super) fn set_storey_height(&mut self, input: &Value) -> Answer {
        let ask: SetStoreyHeight = read(input)?;
        if !HEIGHTS.contains(&ask.height) {
            return Err("a storey is between 2.2 and 12 m high".to_owned());
        }
        let id = self.storey(Some(&ask.storey))?;
        let building = self.building_of(id)?;
        self.edit(|t| {
            let heights = t.heights(building);
            let old = t.set_height(building, id, ask.height)?;
            t.marks_follow(building, &heights)?;
            let mut answer = Map::new();
            answer.insert(
                "done".into(),
                json!(format!(
                    "{} is {} m high; it was {} m",
                    t.name_of(id),
                    round(ask.height),
                    round(old)
                )),
            );
            answer.insert("storeys".into(), t.levels(building));
            Ok(answer)
        })
    }

    /// Gives a storey another height. Answers with the old one.
    fn set_height(&mut self, building: ObjectId, id: ObjectId, height: f64) -> Result<f64, String> {
        let stack = self.stack(building);
        let at = stack
            .iter()
            .position(|f| f.id == id)
            .ok_or("the storey has no level")?;
        let old = self.height_of(&stack, at);
        let by = height - old;
        if by.abs() < 0.001 {
            return Ok(old);
        }
        // A door or a window must still fit under the top of its wall.
        for hosted in &self.layout(id).hosted {
            let top = hosted.item.sill + hosted.item.height;
            if by < 0.0 && top + 0.1 > height {
                return Err(format!("{} reaches {} m high", hosted.name, round(top)));
            }
        }
        let next = stack.get(at + 1).map(|f| f.level);
        self.fit_height(id, (old, height), next)?;
        // A roof or a ceiling at the top of the storey stays there.
        let snapshot = self.workspace.snapshot();
        let beside = outside::parts(&snapshot);
        for (kind, field) in [
            (types::ROOF, "base_offset"),
            (types::CEILING, "height_offset"),
            (types::FLOOR, "top_offset"),
        ] {
            for id in self.elements(id, |k| k == kind) {
                let now = spatial::get(&snapshot, id)
                    .and_then(|o| stored_fields(&snapshot, &o).get(field)?.as_f64());
                if let Some(now) = now.filter(|v| *v > old / 2.0 && !beside.contains(&id)) {
                    self.set(&[id], field, json!(now + by))?;
                }
            }
        }
        if let Some(next) = stack.get(at + 1) {
            self.raise(building, next.elevation, by)?;
        }
        Ok(old)
    }
}

fn from_of(stack: &[Floor], id: ObjectId) -> usize {
    stack.iter().position(|f| f.id == id).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_that_start_with_the_storey_get_another_start() {
        assert_eq!(renumbered("D204", 5).as_deref(), Some("D504"));
        assert_eq!(renumbered("1012", 11).as_deref(), Some("1112"));
        assert_eq!(renumbered("Door 7", 5), None);
        assert_eq!(
            (hundreds("204"), hundreds("1012"), hundreds("12")),
            (Some(2), Some(10), None)
        );
    }
}
