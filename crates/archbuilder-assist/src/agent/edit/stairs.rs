//! Stairs and elevators through all storeys: put in, moved to another place, taken out. The hole
//! in each floor follows the stair by itself; the railings, the walls around and the doors are
//! made here.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::{elevator, railing, room, spatial, stair, types};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::grow::parts;
use super::layout::{
    Edge, Layout, P, Region, Side, axis, bounds, dot, inside, length, local, plus, sub, unit,
};
use super::slide::Obstacle;
use super::storeys::Floor;
use super::swap::slack;
use super::{id_of, ids, round, uses};
use crate::Rules;
use crate::agent::Answer;
use crate::agent::tools::{Toolbox, read, tool};
use crate::catalog::Catalog;
use crate::complete::site::Rect;
use crate::plan::Use;
use crate::provider::Tool;

/// The least floor in front of the first and after the last step.
const LANDING: f64 = 0.9;
/// A space beside a stair is of use from here.
const GAP: f64 = 0.9;
/// The free floor in front of a door to a stair or an elevator.
const GATE: f64 = 1.1;
/// The step in which places are looked for.
const STEP: f64 = 0.25;
/// How many places are tried in full.
pub(super) const TRIES: usize = 12;
/// How far a stair may reach into the walls on both sides.
const SLIP: f64 = 0.01;
/// How far a railing stands inside the edge of the hole.
const EDGE: f64 = 0.05;

/// What to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Action {
    /// A new one through all storeys with rooms.
    Add,
    /// The same one at another place.
    Move,
    /// Takes it out of all storeys.
    Remove,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    #[default]
    Stair,
    Elevator,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditStairs {
    action: Action,
    /// A stair when absent.
    #[serde(default)]
    kind: Kind,
    /// Which one, by name or identifier, when there are several.
    #[serde(default)]
    which: Option<String>,
    /// The room it comes to stand in, or gets its place from, by number, name or identifier.
    /// Without it the best place beside a hall or a corridor is taken.
    #[serde(default)]
    room: Option<String>,
    /// The storey of that room, when its name or number stands on several.
    #[serde(default)]
    storey: Option<String>,
    /// Toward which side of the room, or of the building, it comes: `north`, `south`, `east` or
    /// `west`.
    #[serde(default)]
    side: Option<Side>,
    /// Only to push it a little within its place: exactly this many meters toward `side`. Leave
    /// it out to find a new place.
    #[serde(default)]
    distance: Option<f64>,
    /// The building, when there are several.
    #[serde(default)]
    building: Option<String>,
}

pub(super) fn tools() -> Vec<Tool> {
    vec![tool::<EditStairs>(
        "edit_stairs",
        "Adds, moves or removes a stair or an elevator in all storeys at once, with the holes in \
         the floors, the railings, and walls and doors around it where it needs a room of its \
         own. It finds the place itself: free on every storey, beside a hall or a corridor, with \
         another shape of flight where that fits, or by changing places with the room beside it. \
         To move a stair, `action` move is enough; `room` and `side` say where to. A refusal \
         names what works: use one of those in the next call.",
    )]
}

/// The shortest comfortable stride on a stair.
const STRIDE: f64 = 0.605;

/// A rectangle in plan with a way in on one side.
#[derive(Debug, Clone, Copy)]
pub(super) struct Body {
    pub(super) center: P,
    /// From the way in to the back.
    pub(super) d: P,
    /// Half the size along `d` and across it.
    pub(super) half: P,
    /// The floor in front of the first step, which people also pass; 0 for an elevator.
    pub(super) landing: f64,
    /// Whether people leave a stair at the other end than they come.
    pub(super) through: bool,
}

impl Body {
    /// The direction out of the side `k`: the way in, the back, left and right.
    pub(super) fn out(&self, k: usize) -> P {
        let [x, y] = self.d;
        [[-x, -y], [x, y], [-y, x], [y, -x]][k]
    }

    fn reach(&self, k: usize) -> f64 {
        self.half[usize::from(k > 1)]
    }

    /// A point on the side `k`, `t` of half its length from the middle.
    fn on(&self, k: usize, t: f64) -> P {
        let along = if k > 1 { self.d } else { self.out(2) };
        let half = self.half[usize::from(k < 2)];
        plus(
            plus(self.center, self.out(k), self.reach(k)),
            along,
            t * half,
        )
    }

    /// The middle of the way in through the side `k`: the front, or a side beside the landing.
    fn gate(&self, k: usize) -> P {
        if k == 0 {
            self.on(0, 0.0)
        } else {
            self.on(k, self.landing / 2.0 / self.half[0] - 1.0)
        }
    }

    /// How far the wall beside the side `k` may be: a stair room may be larger than its stair.
    fn play(&self, k: usize) -> f64 {
        match (self.landing > 0.0, k) {
            (false, _) => 0.08,
            (_, 0 | 1) => 1.0,
            _ => 0.5,
        }
    }

    /// The part nobody can walk over: without the landings.
    pub(super) fn solid(&self) -> Self {
        let cut = [self.landing, if self.through { self.landing } else { 0.0 }];
        Self {
            center: plus(self.center, self.d, (cut[0] - cut[1]) / 2.0),
            half: [self.half[0] - (cut[0] + cut[1]) / 2.0, self.half[1]],
            ..*self
        }
    }

    pub(super) fn corners(&self) -> [P; 4] {
        [
            self.on(0, 1.0),
            self.on(0, -1.0),
            self.on(1, -1.0),
            self.on(1, 1.0),
        ]
    }

    /// Whether a shape reaches into the rectangle.
    fn meets(&self, points: &[P]) -> bool {
        // Separated along an axis of either shape means apart.
        let own = self.corners();
        let n = points.len();
        let mut axes = vec![self.d, self.out(2)];
        axes.extend((0..n).filter_map(|k| unit(sub(points[(k + 1) % n], points[k]))));
        axes.iter().all(|a| {
            let u = [-a[1], a[0]];
            let span = |p: &[P]| {
                p.iter()
                    .map(|p| dot(*p, u))
                    .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)))
            };
            let ((a, b), (c, d)) = (span(&own), span(points));
            a + 0.02 < d && c + 0.02 < b
        })
    }
}

/// A storey the stair or the elevator goes through.
pub(super) struct Level {
    pub(super) storey: ObjectId,
    pub(super) layout: Layout,
    pub(super) obstacles: Vec<Obstacle>,
}

/// Where it stands on one storey.
#[derive(Clone, Copy)]
pub(super) struct Spot {
    pub(super) region: usize,
    /// The sides that are at a wall.
    pub(super) at_wall: [bool; 4],
    /// The side with the door.
    pub(super) gate: usize,
}

/// A place that is free on every storey.
pub(super) struct Place {
    pub(super) body: Body,
    pub(super) spots: Vec<Spot>,
    pub(super) price: f64,
}

/// What a place must fulfil.
pub(super) struct Wish {
    pub(super) kind: Kind,
    /// Whether it gets walls around it.
    pub(super) walled: bool,
    /// Whether the building has stairs behind walls, for several homes or offices.
    pub(super) shared: bool,
    /// The storey and the room it goes to.
    pub(super) room: Option<(usize, ObjectId)>,
    pub(super) side: Option<Side>,
    /// Where it stood.
    pub(super) old: Option<Body>,
    /// Whether the room it goes to gets the place where it stood.
    pub(super) swap: bool,
    /// As in [`Search`].
    pub(super) roomy: bool,
}

/// What is looked for, and in what.
pub(super) struct Search {
    pub(super) building: ObjectId,
    pub(super) kind: Kind,
    /// The model before the edit.
    pub(super) base: Snapshot,
    pub(super) levels: Vec<Level>,
    /// The stair as it stands; empty for a new one.
    pub(super) group: Vec<ObjectId>,
    pub(super) old: Option<Body>,
    /// Whether stairs stand in rooms of their own here.
    pub(super) own: bool,
    /// Whether several homes or offices share them.
    pub(super) shared: bool,
    /// Whether a living room takes the stair only when most of it is left.
    pub(super) roomy: bool,
}

/// Whether a room of this use can be given up for the first stair of a building.
/// The largest room that is given up for a stair, in square meters.
const SMALL_ROOM: f64 = 16.0;

fn spared(use_: Option<Use>) -> bool {
    matches!(
        use_,
        Some(Use::Storage | Use::Technical | Use::Office | Use::GuestRoom | Use::Bedroom)
    )
}

fn open(use_: Option<Use>) -> bool {
    matches!(use_, Some(Use::Hall | Use::Corridor | Use::Lobby))
}

/// Whether people of the whole building may pass here: the hall of a flat is only for its own.
fn common(use_: Option<Use>, shared: bool) -> bool {
    use_ == Some(Use::Stair) || open(use_) && !(shared && use_ == Some(Use::Hall))
}

pub(super) fn use_of(layout: &Layout, at: usize) -> Option<Use> {
    let room = layout.regions[at].room.as_ref()?;
    uses::of_name(&room.name)
}

impl Toolbox<'_> {
    pub(super) fn edit_stairs(&mut self, input: &Value) -> Answer {
        let ask: EditStairs = read(input)?;
        let building = self.building(ask.building.as_deref())?;
        if ask.distance.is_some() && (ask.action != Action::Move || ask.side.is_none()) {
            return Err("give a distance only with `move` and a side".to_owned());
        }
        if ask.distance.is_some_and(|d| !(0.05..=100.0).contains(&d)) {
            return Err("give a distance between 0.05 and 100 m".to_owned());
        }
        let group = match ask.action {
            Action::Add => Vec::new(),
            _ => self.group(building, ask.kind, ask.which.as_deref())?,
        };
        match ask.action {
            Action::Remove => self.edit(|t| t.remove_group(building, ask.kind, &group)),
            Action::Add
                if ask.kind == Kind::Stair
                    && ask.room.is_none()
                    && ask.side.is_none()
                    && self
                        .group(building, Kind::Stair, None)
                        .is_err_and(|e| e.starts_with("the building has no")) =>
            {
                self.edit(|t| t.first_stair(building, true))
            }
            _ => self.edit(|t| t.settle(building, &ask, group, false)),
        }
    }

    /// A stair for a building that has none: where there is space for it, else in the hall with a
    /// small room beside it, the smallest first, that becomes part of the hall on every storey.
    /// `anywhere`: else also where it takes much of a room, for a person who asks for a stair.
    pub(super) fn first_stair(
        &mut self,
        building: ObjectId,
        anywhere: bool,
    ) -> Result<Map<String, Value>, String> {
        let ask: EditStairs = read(&json!({ "action": "add" }))?;
        if let Ok(done) = self.attempt(|t| t.settle(building, &ask, Vec::new(), true)) {
            return Ok(done);
        }
        let ground = self.served(building).first().map(|f| self.layout(f.id));
        let ground = ground.ok_or("the building has no storey with rooms")?;
        let uses = |k: &usize| use_of(&ground, *k);
        let all = 0..ground.regions.len();
        let beds = all
            .clone()
            .filter(|k| uses(k) == Some(Use::Bedroom))
            .count();
        let mut rooms: Vec<&Region> = all
            .filter(|k| spared(uses(k)) && (uses(k) != Some(Use::Bedroom) || beds > 1))
            .map(|k| &ground.regions[k])
            .filter(|r| r.area <= SMALL_ROOM)
            .collect();
        rooms.sort_by(|a, b| a.area.total_cmp(&b.area));
        for room in rooms {
            let at = room.room.as_ref().map(|r| r.point);
            let done = self.attempt(|t| {
                let mut told = t.join_to_hall(building, at.ok_or("the stair cannot be read")?)?;
                let mut done = t.settle(building, &ask, Vec::new(), true)?;
                if let Some(also) = done.get("also").and_then(Value::as_array) {
                    told.extend(also.iter().cloned());
                }
                done.insert("also".into(), json!(told));
                Ok(done)
            });
            if done.is_ok() {
                return done;
            }
        }
        self.settle(building, &ask, Vec::new(), !anywhere)
    }

    /// Makes the room at a place part of the hall beside it, on every storey. Says which.
    fn join_to_hall(&mut self, building: ObjectId, at: P) -> Result<Vec<Value>, String> {
        let mut told = Vec::new();
        for floor in self.served(building) {
            let layout = self.layout(floor.id);
            let mut all = layout.regions.iter();
            let k = all.position(|r| inside(&r.polygon, at));
            let k = k
                .filter(|k| spared(use_of(&layout, *k)))
                .ok_or("no hall or corridor is beside it on every storey")?;
            let region = &layout.regions[k];
            let hall = region
                .edges
                .iter()
                .flat_map(|e| layout.across(k, e))
                .filter_map(|a| a.region)
                .find(|a| open(use_of(&layout, *a)))
                .ok_or("no hall or corridor is beside it on every storey")?;
            let contents = self.contents(floor.id);
            self.empty(region, &contents)?;
            let opened = self.open_between(&layout, hall, k)?;
            self.erase(region.room.iter().map(|r| r.id).collect())?;
            told.push(json!(format!(
                "{} is now part of {}; {} m of wall were taken away",
                region.label(),
                layout.regions[hall].label(),
                round(opened)
            )));
        }
        Ok(told)
    }

    /// The stairs that stand above each other, or the elevator, that is meant.
    fn group(
        &self,
        building: ObjectId,
        kind: Kind,
        which: Option<&str>,
    ) -> Result<Vec<ObjectId>, String> {
        let key = match kind {
            Kind::Stair => types::STAIR,
            Kind::Elevator => types::ELEVATOR,
        };
        let snapshot = self.workspace.snapshot();
        let stack = self.stack(building);
        let mut groups: Vec<(Vec<P>, Vec<ObjectId>)> = Vec::new();
        for floor in &stack {
            for object in spatial::children(&snapshot, key, floor.id) {
                let outline = match kind {
                    Kind::Stair => {
                        stair::Placed::of(&snapshot, &object).map_or(Vec::new(), |p| p.outline())
                    }
                    Kind::Elevator => Vec::new(),
                };
                let same = groups
                    .iter_mut()
                    .find(|(o, _)| !outline.is_empty() && stair::outlines_overlap(o, &outline));
                match same {
                    Some((o, list)) => {
                        *o = outline;
                        list.push(object.id);
                    }
                    None => groups.push((outline, vec![object.id])),
                }
            }
        }
        let word = if kind == Kind::Stair {
            "stair"
        } else {
            "elevator"
        };
        if let Some(which) = which {
            let found = self.named(key, which, None)?;
            groups.retain(|(_, list)| list.iter().any(|id| found.contains(id)));
        }
        match groups.len() {
            0 => Err(format!("the building has no {word}")),
            1 => Ok(groups.remove(0).1),
            _ => Err(format!(
                "say which {word}: {}",
                groups
                    .iter()
                    .map(|(_, list)| format!("{} ({})", self.name_of(list[0]), list[0]))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// The railings that stand free at the edge of the holes of these stairs.
    fn guards_of(&self, stairs: &[ObjectId]) -> Vec<ObjectId> {
        let snapshot = self.workspace.snapshot();
        let holes: Vec<Vec<P>> = stairs
            .iter()
            .filter_map(|id| stair::Placed::of(&snapshot, &*spatial::get(&snapshot, *id)?))
            .map(|p| p.outline())
            .collect();
        let near = |p: P| {
            holes.iter().any(|h| {
                let u = axis(h);
                let own: Vec<P> = h.iter().map(|p| local(*p, u)).collect();
                let ((low, high), p) = (bounds(&own), local(p, u));
                (0..2).all(|i| p[i] > low[i] - 0.3 && p[i] < high[i] + 0.3)
            })
        };
        spatial::objects(&snapshot, types::RAILING)
            .iter()
            .filter(|r| {
                railing::Railing::from_values(&r.values).is_some_and(|r| {
                    r.host.is_none()
                        && !r.path.is_empty()
                        && r.path.iter().all(|p| near([p.point[0], p.point[1]]))
                })
            })
            .map(|r| r.id)
            .collect()
    }

    pub(super) fn remove_group(
        &mut self,
        building: ObjectId,
        kind: Kind,
        group: &[ObjectId],
    ) -> Result<Map<String, Value>, String> {
        let name = self.name_of(group[0]);
        let old = self.body_of(kind, group)?;
        let guards = self.guards_of(group);
        self.erase(group.iter().copied().chain(guards).collect())?;
        let mut answer = Map::new();
        answer.insert(
            "done".into(),
            json!(format!("{name} is gone from all storeys")),
        );
        let mut notes = self.reuse(building, kind, old.center)?;
        let snapshot = self.workspace.snapshot();
        let left = |key: &str| {
            self.stack(building)
                .iter()
                .any(|f| !spatial::children(&snapshot, key, f.id).is_empty())
        };
        if kind == Kind::Stair && !left(types::STAIR) && self.served(building).len() > 1 {
            notes.push("no stair leads to the upper storeys now".to_owned());
        }
        if !notes.is_empty() {
            answer.insert("also".into(), json!(notes));
        }
        Ok(answer)
    }

    /// The storeys with rooms, from the lowest up.
    pub(super) fn served(&self, building: ObjectId) -> Vec<Floor> {
        let mut stack = self.stack(building);
        stack.retain(|f| f.rooms);
        stack
    }

    /// Gives the rooms a stair or an elevator stood alone in another use.
    pub(super) fn reuse(
        &mut self,
        building: ObjectId,
        kind: Kind,
        at: P,
    ) -> Result<Vec<String>, String> {
        let mut notes = Vec::new();
        for floor in self.served(building) {
            let layout = self.layout(floor.id);
            let Some(k) = layout.regions.iter().position(|r| inside(&r.polygon, at)) else {
                continue;
            };
            let storage = uses::name(Use::Storage, self.turkish());
            match (&layout.regions[k].room, use_of(&layout, k)) {
                (Some(room), Some(Use::Stair)) => {
                    // The flats around a stair still need their way.
                    let name = if doors_of(&layout, k) > 1 {
                        uses::name(Use::Corridor, self.turkish())
                    } else {
                        storage
                    };
                    self.set(&[room.id], "name", json!(name))?;
                    notes.push(format!("{} is now {}", room.label, self.name_of(room.id)));
                }
                (None, _) if kind == Kind::Elevator => {
                    let point = room::pole_of(std::slice::from_ref(&layout.regions[k].polygon))
                        .unwrap_or(at);
                    self.name_room(floor.id, point, storage)?;
                }
                _ => {}
            }
        }
        Ok(notes)
    }

    fn name_room(&mut self, storey: ObjectId, at: P, name: &str) -> Result<ObjectId, String> {
        let mut params = json!({ "storey": storey.to_string(), "points": [at], "name": name });
        if let Some(number) = self.free_number(storey) {
            params["number"] = json!(number);
        }
        self.act("archbuilder.room.place", params)?;
        let now = self.layout(storey);
        now.regions
            .iter()
            .filter(|r| inside(&r.polygon, at))
            .find_map(|r| r.room.as_ref().map(|r| r.id))
            .ok_or_else(|| "the new room was not placed".to_owned())
    }

    /// The rectangle a stair needs on all its storeys with the floor before and after it, or the
    /// shaft of an elevator.
    pub(super) fn body_of(&self, kind: Kind, group: &[ObjectId]) -> Result<Body, String> {
        let snapshot = self.workspace.snapshot();
        let get = |id: ObjectId| spatial::get(&snapshot, id).ok_or("the stair cannot be read");
        let (mut points, mut dir) = (Vec::new(), None);
        let (mut landing, mut through) = (0.0_f64, false);
        for id in group {
            let object = get(*id)?;
            if kind == Kind::Elevator {
                let lift = elevator::Elevator::from_values(&object.values)
                    .ok_or("the stair cannot be read")?;
                points.extend(lift.shaft_outline());
                let [a, b] = lift.door_line();
                let door = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
                dir = unit(sub(lift.center, door));
                continue;
            }
            let placed = stair::Placed::of(&snapshot, &object).ok_or("the stair cannot be read")?;
            let run = placed
                .layout
                .as_ref()
                .map_err(|_| "the stair cannot be read")?;
            let first = run.runs.first().ok_or("the stair cannot be read")?;
            let width = placed.stair.width;
            let (at, away) = run.arrival();
            points.extend(run.footprint());
            points.extend(run.opening());
            for (p, d) in [(first.start, [-first.dir[0], -first.dir[1]]), (at, away)] {
                points.push(plus(p, d, width.max(LANDING)));
            }
            landing = landing.max(width.max(LANDING));
            through |= dot(away, first.dir) > 0.5;
            dir = dir.or(Some(first.dir));
        }
        let d = dir.ok_or("the stair cannot be read")?;
        let own: Vec<P> = points.iter().map(|p| local(*p, d)).collect();
        let (low, high) = bounds(&own);
        let middle = [
            f64::midpoint(low[0], high[0]),
            f64::midpoint(low[1], high[1]),
        ];
        Ok(Body {
            center: super::layout::world(middle, d),
            d,
            half: [(high[0] - low[0]) / 2.0, (high[1] - low[1]) / 2.0],
            landing,
            through,
        })
    }

    /// Makes a stair for each storey, or an elevator, anywhere: [`Self::settle`] finds the place.
    pub(super) fn make(
        &mut self,
        building: ObjectId,
        kind: Kind,
        (shape, turn): (&str, &str),
    ) -> Result<Vec<ObjectId>, String> {
        let served = self.served(building);
        let rules = Rules::named(if self.turkish() { "tr" } else { "default" })
            .map_err(|_| "the stair cannot be read")?;
        let snapshot = self.workspace.snapshot();
        let lifts = spatial::objects(&snapshot, types::ELEVATOR);
        if kind == Kind::Elevator {
            let made = self.act(
                "archbuilder.elevator.create",
                json!({
                    "storey": served[0].id.to_string(), "center": [0.0, 0.0], "to": [0.0, -5.0],
                    "car_width": rules.num("elevator.car.width"),
                    "car_depth": rules.num("elevator.car.depth"),
                    "door_width": rules.num("elevator.car.door"),
                    "top_level": served[served.len() - 1].level.to_string(),
                    "stops": served.iter().map(|f| f.level.to_string()).collect::<Vec<_>>(),
                }),
            )?;
            return Ok(vec![id_of(&made, "elevator")?]);
        }
        // Several homes on one stair want a wider one.
        let homes = lifts.len() + usize::from(served.len() > 3);
        let width = rules.num(if homes > 0 {
            "stair.min_width.residential"
        } else {
            "stair.min_width.dwelling"
        });
        let riser = rules.num(if lifts.is_empty() {
            "stair.max_riser.no_elevator"
        } else {
            "stair.max_riser.elevator"
        });
        let mut out = Vec::new();
        for pair in served.windows(2) {
            // A low riser gets a deeper tread: twice the one and the other are a stride.
            let height = pair[1].elevation - pair[0].elevation;
            let rise = height / (height / riser).ceil().max(1.0);
            let tread = rules.num("stair.min_tread").max(STRIDE - 2.0 * rise);
            let made = self.act(
                "archbuilder.stair.create",
                json!({
                    "storey": pair[0].id.to_string(), "start": [0.0, 0.0], "to": [0.0, 5.0],
                    "shape": shape, "turn": turn, "width": width, "tread": tread,
                    "max_riser": riser, "top_level": pair[1].level.to_string(),
                }),
            )?;
            out.push(id_of(&made, "stair")?);
        }
        Ok(out)
    }

    /// Finds a place for the group and puts it there.
    fn settle(
        &mut self,
        building: ObjectId,
        ask: &EditStairs,
        group: Vec<ObjectId>,
        roomy: bool,
    ) -> Result<Map<String, Value>, String> {
        let kind = ask.kind;
        let base = self.workspace.snapshot();
        let served = self.served(building);
        if served.len() < 2 {
            return Err("the building has only one storey with rooms".to_owned());
        }
        let room = match &ask.room {
            Some(wanted) => {
                let (id, storey) = self.room(wanted, ask.storey.as_deref())?;
                let at = served
                    .iter()
                    .position(|f| f.id == storey)
                    .ok_or("the room is in another building")?;
                Some((at, id))
            }
            None => None,
        };
        let old = if group.is_empty() {
            None
        } else {
            let guards = self.guards_of(&group);
            self.erase(guards)?;
            Some(self.body_of(kind, &group)?)
        };
        let levels: Vec<Level> = served
            .iter()
            .map(|f| Level {
                storey: f.id,
                layout: self.layout(f.id),
                obstacles: self.obstacles_but(f.id, &group),
            })
            .collect();
        if let (Some(by), Some(side), Some(body)) = (ask.distance, ask.side, &old) {
            return self.push_aside(&levels, kind, &group, body, side, by);
        }
        // Whether stairs stand in rooms of their own here, and whether several homes or offices
        // share them.
        let (mut own, mut shared) = (false, false);
        for layout in levels.iter().map(|l| &l.layout) {
            for k in 0..layout.regions.len() {
                let use_ = use_of(layout, k);
                own |= matches!(use_, Some(Use::Stair | Use::Corridor));
                shared |= use_ == Some(Use::Corridor)
                    || use_ == Some(Use::Stair) && doors_of(layout, k) > 1;
            }
        }
        let search = Search {
            building,
            kind,
            base,
            levels,
            group,
            old,
            own,
            shared,
            roomy,
        };
        let mut why = BTreeMap::new();
        if let Some(done) = self.find_place(&search, room, ask.side, &mut why)? {
            return Ok(done);
        }
        let mut why: Vec<(String, usize)> = why.into_iter().collect();
        // Most places fail at the walls of a room, which says little; what else is there says more.
        why.sort_by_key(|(w, n)| (w.ends_with(" no space for it there"), std::cmp::Reverse(*n)));
        let why: Vec<String> = why.into_iter().take(3).map(|(w, _)| w).collect();
        Err(self.next_steps(
            &search,
            ask.room.is_some() || ask.side.is_some(),
            &why.join("; "),
        )?)
    }

    /// Moves the group straight by a distance, where its place and its walls allow it.
    pub(super) fn push_aside(
        &mut self,
        levels: &[Level],
        kind: Kind,
        group: &[ObjectId],
        body: &Body,
        side: Side,
        by: f64,
    ) -> Result<Map<String, Value>, String> {
        let way = (0..4)
            .map(|k| body.out(k))
            .find(|d| Side::of(*d) == side)
            .ok_or("it stands at another angle than the sides of the plan")?;
        let moved = Body {
            center: plus(body.center, way, by),
            ..*body
        };
        let mut hosts = Vec::new();
        for level in levels {
            let at = level
                .layout
                .regions
                .iter()
                .position(|r| inside(&r.polygon, body.center))
                .ok_or("the stair cannot be read")?;
            hosts.push(at);
        }
        let mut at = levels.iter().zip(&hosts);
        if let Err(reason) = at.try_for_each(|(l, at)| free(l, *at, &moved, false).map(|_| ())) {
            return Err(match slack(levels, body, side) {
                Some(d) if d < by => format!("{reason}. A distance of {} m works", round(d)),
                _ => format!(
                    "{reason}. Without `distance` it goes to the nearest free place, also into \
                     another room"
                ),
            });
        }
        self.shift(group, [way[0] * by, way[1] * by])?;
        if kind == Kind::Stair {
            self.guard(group)?;
        }
        for (level, at) in levels.iter().zip(&hosts) {
            self.still_walkable(level, *at, 0)?;
            self.clear_floor(level.storey, &moved)?;
        }
        let mut answer = Map::new();
        answer.insert(
            "done".into(),
            json!(format!(
                "{} moved {} m {} in all storeys",
                self.name_of(group[0]),
                round(by),
                side.name()
            )),
        );
        Ok(answer)
    }

    /// Puts the group in a place. Gives what followed and what it stands beside or in.
    pub(super) fn put(
        &mut self,
        levels: &[Level],
        group: &[ObjectId],
        body: &Body,
        place: &Place,
        wish: &Wish,
    ) -> Result<(Vec<String>, String), String> {
        let to = &place.body;
        let angle = to.d[1].atan2(to.d[0]) - body.d[1].atan2(body.d[0]);
        if angle.sin().abs() > 1e-9 || angle.cos() < 0.0 {
            self.act(
                "archbuilder.modify.rotate",
                json!({ "objects": ids(group), "base": body.center, "angle": angle }),
            )?;
        }
        self.shift(group, sub(to.center, body.center))?;
        let mut notes = Vec::new();
        let mut shown = BTreeSet::new();
        for (level, spot) in levels.iter().zip(&place.spots) {
            let storey = level.storey;
            let before = self.contents(storey);
            if wish.walled {
                let beside = self.enclose(level, *spot, to, wish.kind)?;
                shown.insert(beside);
                if !spot.at_wall.contains(&false) {
                    let region = &level.layout.regions[spot.region];
                    self.empty(region, &before)?;
                    if let Some(room) = region.room.as_ref().filter(|_| wish.old.is_none()) {
                        let now = self.name_of(room.id);
                        if wish.kind == Kind::Stair && now != room.label {
                            notes.push(format!("{} is now {now}", room.label));
                        }
                    }
                    continue;
                }
                self.still_walkable(level, spot.region, 1)?;
            } else {
                shown.insert(level.layout.regions[spot.region].label());
                self.still_walkable(level, spot.region, 0)?;
            }
            self.clear_floor(storey, to)?;
            notes.extend(self.refit(storey, &before)?);
        }
        if wish.kind == Kind::Stair {
            self.guard(group)?;
        }
        Ok((notes, shown.into_iter().collect::<Vec<_>>().join(", ")))
    }

    /// The stairs that start on a storey or come up to it, with their landings.
    pub(super) fn stairs_at(&self, storey: ObjectId) -> Vec<Body> {
        let snapshot = self.workspace.snapshot();
        let stack = self
            .building_of(storey)
            .map(|b| self.stack(b))
            .unwrap_or_default();
        let at = stack.iter().position(|f| f.id == storey).unwrap_or(0);
        let near = stack.iter().take(at + 1).skip(at.saturating_sub(1));
        near.flat_map(|f| spatial::children(&snapshot, types::STAIR, f.id))
            .filter_map(|s| self.body_of(Kind::Stair, &[s.id]).ok())
            .collect()
    }

    /// Takes away the furniture under a stair, and sets the rest of its room out again.
    fn clear_floor(&mut self, storey: ObjectId, body: &Body) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let gone: Vec<ObjectId> = spatial::children(&snapshot, types::COMPONENT, storey)
            .iter()
            .filter_map(|o| archbuilder_model::family::loaded::Component::of(o))
            .filter(|c| body.meets(&super::furnish::footprint(&snapshot, c)))
            .map(|c| c.id)
            .collect();
        let contents = self.contents(storey);
        let rooms: BTreeSet<ObjectId> = gone
            .iter()
            .filter_map(|id| contents.pieces.get(id).copied())
            .collect();
        self.erase(gone)?;
        for room in rooms {
            // What is left stays where nothing else has a place.
            let _ = self.attempt(|t| t.furnish_room(storey, room, None));
        }
        Ok(())
    }

    /// Refuses when the host of the stair, with `more` new regions beside it, is no longer one
    /// room a person can walk through, or when a room does not close any more.
    pub(super) fn still_walkable(
        &self,
        level: &Level,
        at: usize,
        more: usize,
    ) -> Result<(), String> {
        let now = self.layout(level.storey);
        let old = &level.layout.regions[at];
        if now.regions.len() != level.layout.regions.len() + more {
            return Err(format!("the walls would cut {} in two", old.label()));
        }
        let Some(room) = &old.room else { return Ok(()) };
        let snapshot = self.workspace.snapshot();
        for entry in room::of_storey(&snapshot, level.storey) {
            if entry.area().is_none() && level.layout.of_room(entry.id).is_ok() {
                return Err(format!(
                    "the walls of {} would not close",
                    super::label(&entry.room)
                ));
            }
        }
        let host = now.of_room(room.id)?;
        let obstacles = self.obstacles(level.storey);
        if parts(&now, host, &obstacles) > parts(&level.layout, at, &level.obstacles).max(1) {
            return Err(format!("{} would have no way through", room.label));
        }
        if level.layout.joined(at) && !now.joined(host) {
            return Err(format!("{} would lose its door", room.label));
        }
        Ok(())
    }

    #[allow(clippy::too_many_lines, reason = "wall, room and door in this order")]
    /// Builds the walls around a place that no wall is at yet, names the new room and gives it a
    /// door. Says what the door leads to.
    pub(super) fn enclose(
        &mut self,
        level: &Level,
        spot: Spot,
        body: &Body,
        kind: Kind,
    ) -> Result<String, String> {
        let layout = &level.layout;
        let region = &layout.regions[spot.region];
        let catalog = Catalog::read(&self.workspace.snapshot());
        let role = if kind == Kind::Elevator && catalog.get("wall.party").is_some() {
            "wall.party"
        } else {
            "wall.partition"
        };
        let wall_type = catalog.get(role);
        let half = self.half_of(wall_type);
        // The line each side stands on: the baseline of its wall, or that of a new one.
        let mut lines = [([0.0; 2], [0.0; 2]); 4];
        for (k, line) in lines.iter_mut().enumerate() {
            *line = if spot.at_wall[k] {
                let edge = beside(region, body, k).ok_or("the wall is gone")?;
                let wall = layout
                    .wall(edge.wall)
                    .filter(|w| !w.is_arc())
                    .ok_or("a side of the room there is no straight wall")?;
                (wall.start, sub(wall.end, wall.start))
            } else {
                let p = plus(body.on(k, 0.0), body.out(k), half);
                (p, if k > 1 { body.d } else { body.out(2) })
            };
        }
        let cross = |a: usize, b: usize| -> Result<P, String> {
            let ((p, d), (q, e)) = (lines[a], lines[b]);
            let n = [-e[1], e[0]];
            let speed = dot(d, n);
            if speed.abs() < 1e-9 {
                return Err("the walls there meet at no clear angle".to_owned());
            }
            Ok(plus(p, d, dot(sub(q, p), n) / speed))
        };
        for k in (0..4).filter(|k| !spot.at_wall[*k]) {
            let ends = if k > 1 { [0, 1] } else { [2, 3] };
            for end in ends.iter().filter(|e| spot.at_wall[**e]) {
                let p = cross(k, *end)?;
                let edge = beside(region, body, *end).ok_or("the wall is gone")?;
                if let Some(h) = layout.hosted.iter().find(|h| {
                    h.wall == edge.wall && length(sub(h.at, p)) < h.item.width / 2.0 + half + 0.05
                }) {
                    return Err(format!("{} is where the wall would meet the side", h.name));
                }
            }
            let mut params = json!({
                "start": cross(k, ends[0])?, "end": cross(k, ends[1])?,
                "storey": level.storey.to_string(),
            });
            if let Some(id) = wall_type {
                params["type"] = json!(id.to_string());
            }
            self.act("archbuilder.wall.create", params)?;
        }
        let now = self.layout(level.storey);
        let new = now
            .regions
            .iter()
            .position(|r| inside(&r.polygon, body.center))
            .ok_or("the walls around it do not close")?;
        if now.regions[new].area > 8.0 * body.half[0] * body.half[1] {
            return Err("the walls around it do not close".to_owned());
        }
        let whole = !spot.at_wall.contains(&false);
        if let Some(room) = &region.room
            && whole
        {
            if kind == Kind::Elevator {
                self.erase(vec![room.id])?;
            } else {
                let name = uses::name(Use::Stair, self.turkish());
                self.set(&[room.id], "name", json!(name))?;
            }
        } else if let Some(room) = &region.room
            && inside(&now.regions[new].polygon, room.point)
        {
            // The old room keeps its name where it still is.
            let rest = level
                .rest(&now, new, spot.region)
                .ok_or("nothing would be left of the room")?;
            self.shift(&[room.id], sub(rest, room.point))?;
        }
        if kind == Kind::Stair && !whole {
            let name = uses::name(Use::Stair, self.turkish());
            self.name_room(level.storey, body.center, name)?;
        }
        let now = self.layout(level.storey);
        let front = body.gate(spot.gate);
        let edge = beside(&now.regions[new], body, spot.gate).ok_or("the wall is gone")?;
        let wall = now.wall(edge.wall).ok_or("the wall is gone")?;
        let out = plus(
            front,
            body.out(spot.gate),
            body.play(spot.gate) + wall.thickness,
        );
        let out = plus(out, body.out(spot.gate), 0.1);
        let beside = now
            .regions
            .iter()
            .find(|r| inside(&r.polygon, out))
            .map(super::layout::Region::label)
            .ok_or("its door would lead outside")?;
        let there = now
            .along(&edge, (0.0, edge.length()))
            .iter()
            .any(|h| h.kind != "window");
        if there {
            return Ok(beside);
        }
        self.act(
            "archbuilder.door.place",
            json!({
                "wall": edge.wall.to_string(), "distance": wall.distance_of(front),
                "width": 0.9, "height": 2.1,
                "operation": if kind == Kind::Elevator { "sliding" } else { "single_swing" },
            }),
        )?;
        Ok(beside)
    }

    fn half_of(&self, wall_type: Option<ObjectId>) -> f64 {
        let snapshot = self.workspace.snapshot();
        wall_type
            .and_then(|id| spatial::get(&snapshot, id))
            .and_then(|o| archbuilder_model::element_type::WallType::from_values(&o.values))
            .map_or(0.1, |t| t.layers.total())
            / 2.0
    }

    /// Railings around the holes of the stairs: on every side without a wall, except where people
    /// come up or go on.
    fn guard(&mut self, stairs: &[ObjectId]) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let placed: Vec<(ObjectId, stair::Placed)> = stairs
            .iter()
            .filter_map(|id| {
                let object = spatial::get(&snapshot, *id)?;
                Some((object.header.owner?, stair::Placed::of(&snapshot, &object)?))
            })
            .collect();
        let goes_on = |storey: ObjectId| placed.iter().any(|(s, _)| *s == storey);
        for (from, stair) in &placed {
            let Ok(run) = &stair.layout else { continue };
            let building = self.building_of(*from)?;
            let level = stair.base + run.height;
            let Some(above) = self
                .stack(building)
                .into_iter()
                .find(|f| (f.elevation - level).abs() < 0.1)
            else {
                continue;
            };
            let layout = self.layout(above.id);
            let hole = run.opening();
            let (at, away) = run.arrival();
            let d = run.runs.first().map_or([1.0, 0.0], |r| r.dir);
            let own: Vec<P> = hole.iter().map(|p| local(*p, d)).collect();
            let (low, high) = bounds(&own);
            let corner = |x: f64, y: f64| super::layout::world([x, y], d);
            let (l, r, b, t) = (low[0] + EDGE, high[0] - EDGE, low[1] + EDGE, high[1] - EDGE);
            let sides = [
                [corner(l, b), corner(r, b)],
                [corner(r, b), corner(r, t)],
                [corner(r, t), corner(l, t)],
                [corner(l, t), corner(l, b)],
            ];
            let width = stair.stair.width;
            for [p, q] in sides {
                let along = unit(sub(q, p)).unwrap_or(d);
                let out = [along[1], -along[0]];
                let middle = [f64::midpoint(p[0], q[0]), f64::midpoint(p[1], q[1])];
                // A wall close behind the edge guards it.
                let wall = layout
                    .regions
                    .iter()
                    .any(|r| inside(&r.polygon, middle) && r.depth(middle, out) < 0.35)
                    || !layout.regions.iter().any(|r| inside(&r.polygon, middle));
                if wall {
                    continue;
                }
                let mut stretch = Some((p, q));
                if dot(out, away) > 0.9 {
                    // People arrive on one part of this side; on the other the next flight starts.
                    let came = dot(sub(at, p), along);
                    let len = length(sub(q, p));
                    let (low, high) = (came - width / 2.0 - 0.05, came + width / 2.0 + 0.05);
                    stretch = if goes_on(above.id) {
                        None
                    } else if low > len - high {
                        (low > 0.3).then(|| (p, plus(p, along, low)))
                    } else {
                        (len - high > 0.3).then(|| (plus(p, along, high), q))
                    };
                }
                let Some((p, q)) = stretch else { continue };
                let params = json!({
                    "storey": above.id.to_string(), "points": [p, q],
                    "railing_type": self.guard_type()?,
                });
                self.act("archbuilder.railing.create", params)?;
            }
        }
        Ok(())
    }
}

impl Level {
    /// A point for the name of the old room in what is left of it.
    fn rest(&self, now: &Layout, new: usize, old: usize) -> Option<P> {
        let old = &self.layout.regions[old].polygon;
        now.regions
            .iter()
            .enumerate()
            .filter(|(k, r)| *k != new && r.room.is_none())
            .filter_map(|(_, r)| room::pole_of(std::slice::from_ref(&r.polygon)))
            .find(|p| inside(old, *p))
    }
}

/// The edge of a region a side of the body lies at.
fn beside(region: &super::layout::Region, body: &Body, k: usize) -> Option<Edge> {
    let (p, n) = (body.on(k, 0.0), body.out(k));
    let far = |e: &Edge| dot(sub(e.a, p), n);
    region
        .edges
        .iter()
        .filter(|e| dot(e.outward(), n) > 0.99)
        .filter(|e| {
            let t = dot(sub(p, e.a), e.direction());
            t > -1e-6 && t < e.length() + 1e-6
        })
        .filter(|e| far(e) > -0.05 && far(e) < body.play(k) + 0.02)
        .min_by(|a, b| far(a).total_cmp(&far(b)))
        .copied()
}

/// Which sides of a place are at a wall; the error says why the place is not free.
pub(super) fn free(
    level: &Level,
    at: usize,
    body: &Body,
    walled: bool,
) -> Result<[bool; 4], String> {
    let region = &level.layout.regions[at];
    let inner = Body {
        half: [body.half[0] - 0.02, body.half[1] - 0.02],
        ..*body
    };
    let narrow = || format!("{} has no space for it there", region.label());
    for k in 0..4 {
        if [-1.0, 0.0, 1.0]
            .iter()
            .any(|t| !inside(&region.polygon, inner.on(k, *t)))
        {
            return Err(narrow());
        }
    }
    if region.polygon.iter().any(|p| {
        let own = local(sub(*p, body.center), body.d);
        own[0].abs() < inner.half[0] && own[1].abs() < inner.half[1]
    }) {
        return Err(narrow());
    }
    if let Some(o) = level.obstacles.iter().find(|o| inner.meets(&o.points)) {
        return Err(format!("{} is in the way", o.name));
    }
    let mut out = [false; 4];
    for (k, at_wall) in out.iter_mut().enumerate() {
        let gaps = [-0.98, 0.0, 0.98].map(|t| region.depth(inner.on(k, t), body.out(k)) - 0.02);
        let (low, high) = gaps
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), g| (l.min(*g), h.max(*g)));
        *at_wall = high < body.play(k) && !(k == 0 && body.landing > 0.0 && !walled);
        // An open stair needs no more than its landing in front.
        let open = !walled && body.landing > 0.0 && (k == 0 || k == 1 && body.through);
        // Walls around it need one straight line; beside an open stair the wall may step back.
        let usable = if walled {
            low >= GAP
        } else {
            gaps.iter().all(|g| *g < body.play(k) || *g >= GAP)
        };
        if !*at_wall && !usable && !open {
            return Err(narrow());
        }
    }
    // A door may open onto the landing, but not into a wall that is still to come.
    let all = out.iter().all(|w| *w);
    if all && body.landing == 0.0 {
        return Ok(out);
    }
    let keep = if walled && !all { inner } else { inner.solid() };
    for h in level.layout.hosted.iter().filter(|h| h.kind != "window") {
        if region.edges.iter().any(|e| e.wall == h.wall)
            && let Some(floor) = level.layout.door_floor(h, LANDING)
            && keep.meets(&floor)
        {
            return Err(format!("{} opens there", h.name));
        }
    }
    Ok(out)
}

/// The doors and openings around a region.
fn doors_of(layout: &Layout, at: usize) -> usize {
    layout.regions[at]
        .edges
        .iter()
        .flat_map(|e| layout.along(e, (0.0, e.length())))
        .filter(|h| h.kind != "window")
        .count()
}

/// The places that are free on every storey, with what each costs.
pub(super) fn places(
    levels: &[Level],
    body: &Body,
    wish: &Wish,
    why: &mut BTreeMap<String, usize>,
) -> Vec<Place> {
    let main = wish.room.map_or(0, |(k, _)| k);
    let level = &levels[main];
    let mut out: Vec<Place> = Vec::new();
    for (at, region) in level.layout.regions.iter().enumerate() {
        if let Some((_, id)) = wish.room
            && region.room.as_ref().is_none_or(|r| r.id != id)
        {
            continue;
        }
        let u = axis(&region.polygon);
        let polygon: Vec<P> = region.polygon.iter().map(|p| local(*p, u)).collect();
        // A wall of any storey is one to stand at.
        let corners: Vec<P> = levels
            .iter()
            .flat_map(|l| &l.layout.regions)
            .flat_map(|r| &r.polygon)
            .map(|p| local(*p, u))
            .collect();
        for turn in 0..4 {
            let d = [u, [-u[1], u[0]], [-u[0], -u[1]], [u[1], -u[0]]][turn];
            let half = if turn % 2 == 0 {
                body.half
            } else {
                [body.half[1], body.half[0]]
            };
            let lines = |i: usize| -> Vec<f64> {
                let mut out: Vec<f64> = corners
                    .iter()
                    .flat_map(|p| [p[i] - half[i], p[i] + half[i]])
                    .collect();
                let (low, high) = bounds(&polygon);
                let mut x = low[i] + half[i] + STEP;
                while x < high[i] - half[i] {
                    out.push(x);
                    x += STEP;
                }
                out.push(f64::midpoint(low[i], high[i]));
                // The plaster of the walls beside it gives way.
                out.retain(|x| *x > low[i] + half[i] - SLIP && *x < high[i] - half[i] + SLIP);
                out.sort_by(f64::total_cmp);
                out.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
                out
            };
            let (xs, ys) = (lines(0), lines(1));
            if xs.is_empty() || ys.is_empty() {
                *why.entry(format!("{} has no space for it there", region.label()))
                    .or_insert(0) += 1;
            }
            for x in &xs {
                for y in &ys {
                    let body = Body {
                        center: super::layout::world([*x, *y], u),
                        d,
                        ..*body
                    };
                    let went = wish.old.map(|o| sub(body.center, o.center));
                    if went.is_some_and(|w| {
                        length(w) < 0.6 || wish.side.is_some_and(|s| dot(w, s.direction()) < 0.5)
                    }) {
                        continue;
                    }
                    match spots(levels, (main, at), &body, wish) {
                        Ok((spots, price)) => out.push(Place { body, spots, price }),
                        Err(reason) => *why.entry(reason).or_insert(0) += 1,
                    }
                }
            }
        }
    }
    if let Some(side) = wish.side {
        // A place farther toward the side is worth more than a cheaper one.
        let d = side.direction();
        for place in &mut out {
            place.price -= 6.0 * dot(place.body.center, d);
        }
    }
    out
}

/// Whether the room beside a stair well in it still has the least width and area of its use.
fn leaves_enough(room: &Region, use_: Option<Use>, body: &Body) -> bool {
    static RULES: OnceLock<Option<Rules>> = OnceLock::new();
    let rules = RULES.get_or_init(|| Rules::named("default").ok());
    let Some((rules, key)) = rules.as_ref().zip(use_.and_then(uses::rule_key)) else {
        return true;
    };
    let u = axis(&room.polygon);
    let turned = |points: &[P]| Rect::of(points.iter().map(|p| local(*p, u)));
    let (Some(all), Some(well)) = (turned(&room.polygon), turned(&body.corners())) else {
        return true;
    };
    let width = rules.num(&format!("room.{key}.min_width"));
    let area = rules.num(&format!("room.{key}.min_area"));
    let wide = |r: Rect| r.width().min(r.depth()) >= width - 0.005;
    // The strips along the whole room on each side of the well.
    let strips = [
        Rect { x1: well.x0, ..all },
        Rect { x0: well.x1, ..all },
        Rect { y1: well.y0, ..all },
        Rect { y0: well.y1, ..all },
    ];
    let taken = 4.0 * body.half[0] * body.half[1];
    room.area - taken >= area && strips.into_iter().any(wide)
}

#[allow(clippy::too_many_lines, reason = "a list of conditions")]
/// Where a body stands on every storey, and what that costs.
fn spots(
    levels: &[Level],
    (main, at): (usize, usize),
    body: &Body,
    wish: &Wish,
) -> Result<(Vec<Spot>, f64), String> {
    let mut out = Vec::new();
    let mut price = 0.0;
    for (k, level) in levels.iter().enumerate() {
        let layout = &level.layout;
        let region = if k == main {
            at
        } else {
            layout
                .regions
                .iter()
                .position(|r| inside(&r.polygon, body.center))
                .ok_or("an upper storey is smaller")?
        };
        let label = || layout.regions[region].label();
        let use_ = use_of(layout, region);
        let named = wish.room.is_some_and(|(w, _)| w == k);
        let room = &layout.regions[region];
        let taken = || format!("{} has to stay whole", label());
        let well = wish.old.filter(|_| wish.swap).map(|o| o.solid());
        if let Some(well) = &well
            && (open(use_) || use_ == Some(Use::Stair) || inside(&room.polygon, well.center))
        {
            return Err(taken());
        }
        // A stair or an elevator can have stood there before.
        let spare = matches!(use_, Some(Use::Stair | Use::Storage));
        if room.room.is_none()
            || matches!(
                use_,
                Some(
                    Use::Elevator
                        | Use::Services
                        | Use::AirShaft
                        | Use::FireLobby
                        | Use::Bath
                        | Use::Wc
                )
            ) && !named
        {
            return Err(taken());
        }
        let at_wall = free(level, region, body, wish.walled)?;
        let windows = layout.hosted.iter().filter(|h| {
            h.kind == "window"
                && (0..4).any(|k| {
                    at_wall[k]
                        && beside(room, body, k).is_some_and(|e| {
                            let half = body.half[usize::from(k < 2)];
                            e.wall == h.wall
                                && dot(sub(h.at, body.on(k, 0.0)), e.direction()).abs()
                                    < half + h.item.width / 2.0
                        })
                })
        });
        let windows = windows.count();
        let mut gate = 0;
        if wish.walled {
            // The door goes into a hall: through the wall that is there, or through a new one
            // when the place is in the hall itself.
            let leads = |k: &usize| {
                let out = body.out(*k);
                let behind = if at_wall[*k] {
                    let Some(edge) = beside(room, body, *k) else {
                        return false;
                    };
                    let thick = layout.wall(edge.wall).map_or(0.2, |w| w.thickness);
                    dot(sub(edge.a, body.on(*k, 0.0)), out) + thick
                } else {
                    0.3
                };
                // A person stands in front of the door, not on a stair or over a hole.
                let front = Body {
                    center: plus(body.gate(*k), out, behind + GATE / 2.0),
                    d: out,
                    half: [GATE / 2.0 - 0.05, GATE / 2.0 - 0.05],
                    landing: 0.0,
                    through: false,
                };
                let hall = layout
                    .regions
                    .iter()
                    .position(|r| (0..4).all(|k| inside(&r.polygon, front.on(k, 0.0))));
                hall.is_some_and(|j| common(use_of(layout, j), wish.shared))
                    && !level.obstacles.iter().any(|o| front.meets(&o.points))
                    && !well.is_some_and(|w| front.meets(&w.corners()))
            };
            let ways: &[usize] = if body.landing > 0.0 { &[0, 2, 3] } else { &[0] };
            gate = *ways
                .iter()
                .find(|k| leads(k))
                .ok_or("no hall or corridor is beside it on every storey")?;
            if body.through {
                return Err("a stair with two ends does not fit between walls".to_owned());
            }
            if wish.kind == Kind::Elevator && windows > 0 {
                return Err(format!("a window of {} is there", label()));
            }
            let takes = 4.0 * body.half[0] * body.half[1];
            let part = at_wall.contains(&false);
            let small = match &well {
                // The rest of the room and the place it gets.
                Some(w) => {
                    let rest = if part { room.area - takes } else { 0.0 };
                    rest + 4.0 * w.half[0] * w.half[1] < room.area * 0.6
                }
                None => takes > room.area * 0.6 && (part || !spare && !named),
            };
            if small || wish.roomy && part && !named && !leaves_enough(room, use_, body) {
                return Err(format!("{} would get too small", label()));
            }
            if part {
                price += 10.0 * takes / room.area;
            }
        } else {
            let tight = wish.roomy && room.area < 10.0 * body.half[0] * body.half[1];
            match use_ {
                u if open(u) => {}
                Some(Use::Living) if tight => {
                    return Err(format!("{} would get too small", label()));
                }
                Some(Use::Living) if !wish.shared => price += 3.0,
                _ if named => price += 3.0,
                // Nobody wants a stair to end in a bedroom.
                _ => return Err(format!("the stair would open into {}", label())),
            }
        }
        price += f64::from(u32::try_from(windows).unwrap_or(9));
        // Beside walls it leaves the rest of the room whole.
        let walls = at_wall.iter().skip(1).filter(|w| **w).count();
        price += [3.0, 1.5, 0.3, 0.0][walls];
        out.push(Spot {
            region,
            at_wall,
            gate,
        });
    }
    Ok((out, price))
}
