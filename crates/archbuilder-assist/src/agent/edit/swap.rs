//! Which way a stair or an elevator can go: beside a hall, behind walls, in another shape, or into
//! the place of a room that takes the old one instead.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use archbuilder_model::{spatial, types};
use serde_json::{Map, Value, json};

use super::layout::{Side, inside, plus, sub};
use super::stairs::{Body, Kind, Level, Place, Search, Spot, TRIES, Wish, free, places, use_of};
use super::{ids, problems, round, sizes};
use crate::agent::tools::Toolbox;
use crate::plan::Use;

/// The shape and the turn of a new stair.
type Shape = (&'static str, &'static str);
const U: Shape = ("u_turn", "left");
/// How many possibilities a refusal names.
const NAMED: usize = 3;
/// How much a room changes at least to be named with a possibility, in square meters.
const FELT: f64 = 0.3;

/// One way to place it.
#[derive(Clone, Copy)]
struct Way {
    /// Another shape than it has.
    shape: Option<Shape>,
    walled: bool,
    swap: bool,
}

impl Search {
    /// The ways from the one that changes least.
    fn ways(&self) -> Vec<Way> {
        let way = |shape, walled, swap| Way {
            shape,
            walled,
            swap,
        };
        let own = self.old.is_none().then_some(U);
        if self.kind == Kind::Elevator {
            return vec![way(own, true, false)];
        }
        let mut out = vec![way(own, self.own, false), way(own, !self.own, false)];
        // Only the U comes and goes on one side, as a room of its own needs it.
        for shape in [
            ("l_turn", "left"),
            ("l_turn", "right"),
            ("straight", "left"),
        ] {
            out.push(way(Some(shape), false, false));
        }
        // The rooms of a home are not traded for the stair of a whole building.
        if self.old.is_some() && !self.shared {
            out.push(way(None, true, true));
            out.push(way(Some(U), true, true));
        }
        out
    }
}

/// The greatest distance the stair can go to a side in the rooms where it stands, up to 3 m.
pub(super) fn slack(levels: &[Level], body: &Body, side: Side) -> Option<f64> {
    let way = (0..4).map(|k| body.out(k)).find(|d| Side::of(*d) == side)?;
    let fits = |by: f64| {
        let to = Body {
            center: plus(body.center, way, by),
            ..*body
        };
        levels.iter().all(|level| {
            let mut all = level.layout.regions.iter();
            let at = all.position(|r| inside(&r.polygon, body.center));
            at.is_some_and(|at| free(level, at, &to, false).is_ok())
        })
    };
    (2..=60)
        .rev()
        .map(|k| 0.05 * f64::from(k))
        .find(|by| fits(*by))
}

impl Toolbox<'_> {
    /// Puts it in the best place that fits the wishes; none when there is no place.
    pub(super) fn find_place(
        &mut self,
        search: &Search,
        room: Option<(usize, ObjectId)>,
        side: Option<Side>,
        why: &mut BTreeMap<String, usize>,
    ) -> Result<Option<Map<String, Value>>, String> {
        for way in search.ways() {
            let before = self.workspace.calls.len();
            let (group, body, wish, found) = self.along(search, way, (room, side), why)?;
            for place in found.iter().take(TRIES) {
                match self.attempt(|t| t.go(search, (&group, &body), place, &wish)) {
                    Ok(answer) => return Ok(Some(answer)),
                    Err(reason) => *why.entry(reason).or_insert(0) += 100,
                }
            }
            self.back_to(before)?;
        }
        Ok(None)
    }

    /// Why there is no place, and what would work.
    pub(super) fn next_steps(
        &mut self,
        search: &Search,
        wished: bool,
        why: &str,
    ) -> Result<String, String> {
        let mut works: Vec<(String, String)> = Vec::new();
        // Without a room and a side everything was tried already.
        for way in search.ways().into_iter().filter(|_| wished) {
            let before = self.workspace.calls.len();
            let (group, body, wish, found) =
                self.along(search, way, (None, None), &mut BTreeMap::new())?;
            for place in found.iter().take(TRIES) {
                let ground = &search.levels[0].layout.regions[place.spots[0].region];
                let Some(room) = &ground.room else { continue };
                let name = room.label.clone();
                if works.iter().any(|(n, _)| *n == name) {
                    continue;
                }
                let start = self.workspace.calls.len();
                if self
                    .attempt(|t| t.go(search, (&group, &body), place, &wish))
                    .is_ok()
                {
                    works.push((name, self.costs(search)));
                    self.back_to(start)?;
                }
                if works.len() == NAMED {
                    break;
                }
            }
            self.back_to(before)?;
            if works.len() == NAMED {
                break;
            }
        }
        let slides = self.slides(search)?;
        if works.is_empty() {
            let size = match search.old {
                Some(old) => old,
                None => {
                    let way = search.ways()[0];
                    self.attempt(|t| t.along(search, way, (None, None), &mut BTreeMap::new()))?
                        .1
                }
            };
            let next = if slides.is_empty() {
                "Make a room beside the hall larger with `resize_room`, or remove what is in the \
                 way, then call this again"
                    .to_owned()
            } else {
                format!("It can go a little with `side` and `distance`: {slides}")
            };
            return Ok(format!(
                "there is no place of {} × {} m that is free on all {} storeys. {why}. {next}",
                round(2.0 * size.half[0]),
                round(2.0 * size.half[1]),
                search.levels.len()
            ));
        }
        let works: Vec<String> = works
            .into_iter()
            .map(|(room, cost)| format!("\"{room}\" ({cost})"))
            .collect();
        Ok(format!(
            "there is no place as asked. {why}. These work as `room`, without `side`: {}",
            works.join(" or ")
        ))
    }

    /// How far the stair can go to each side in the room where it stands.
    fn slides(&mut self, search: &Search) -> Result<String, String> {
        let Some(old) = &search.old else {
            return Ok(String::new());
        };
        let mut out = Vec::new();
        for side in Side::ALL {
            let Some(by) = slack(&search.levels, old, side) else {
                continue;
            };
            let before = self.workspace.calls.len();
            let done = self.attempt(|t| {
                t.push_aside(&search.levels, search.kind, &search.group, old, side, by)
            });
            if done.is_ok() {
                self.back_to(before)?;
                out.push(format!("{} {} m", side.name(), round(by)));
            }
        }
        Ok(out.join(", "))
    }

    /// The rooms that are larger or smaller than before.
    fn costs(&self, search: &Search) -> String {
        let (old, new) = (sizes(&search.base), sizes(&self.workspace.snapshot()));
        let list: Vec<String> = old
            .iter()
            .filter_map(|(id, was)| {
                let now = new.get(id).map_or(0.0, |n| n.area);
                ((now - was.area).abs() > FELT)
                    .then(|| format!("{} {} → {} m²", was.label, round(was.area), round(now)))
            })
            .take(6)
            .collect();
        if list.is_empty() {
            "no room changes".to_owned()
        } else {
            list.join(", ")
        }
    }

    /// The group in the shape of a way, and the places for it from the best.
    fn along(
        &mut self,
        search: &Search,
        way: Way,
        (room, side): (Option<(usize, ObjectId)>, Option<Side>),
        why: &mut BTreeMap<String, usize>,
    ) -> Result<(Vec<ObjectId>, Body, Wish, Vec<Place>), String> {
        let group = match way.shape {
            Some(shape) => {
                self.erase(search.group.clone())?;
                self.make(search.building, search.kind, shape)?
            }
            None => search.group.clone(),
        };
        let body = self.body_of(search.kind, &group)?;
        let wish = Wish {
            kind: search.kind,
            walled: way.walled,
            shared: search.shared,
            room,
            side,
            old: search.old,
            swap: way.swap,
            roomy: search.roomy,
        };
        let mut found = places(&search.levels, &body, &wish, why);
        found.sort_by(|a, b| a.price.total_cmp(&b.price));
        Ok((group, body, wish, found))
    }

    /// Puts the group in a place and says so; refuses what would leave the model worse.
    fn go(
        &mut self,
        search: &Search,
        (group, body): (&[ObjectId], &Body),
        place: &Place,
        wish: &Wish,
    ) -> Result<Map<String, Value>, String> {
        let (mut notes, shown) = match search.old.filter(|_| wish.swap) {
            Some(old) => self.exchange(search, (group, body), place, wish, &old)?,
            None => self.put(&search.levels, group, body, place, wish)?,
        };
        if let Some(old) = search.old.filter(|_| !wish.swap) {
            notes.extend(self.reuse(search.building, search.kind, old.center)?);
        }
        let now = self.workspace.snapshot();
        if problems(&search.base, &now)["new_errors"] != json!(0) {
            return Err("the model would get new errors".to_owned());
        }
        let after = sizes(&now);
        let open = sizes(&search.base)
            .into_iter()
            .find(|(id, was)| was.area > 0.0 && after.get(id).is_some_and(|n| n.area <= 0.0));
        if let Some((_, room)) = open {
            return Err(format!("the walls of {} would not close", room.label));
        }
        let name = self.name_of(group[0]);
        let mut answer = Map::new();
        answer.insert(
            "done".into(),
            json!(match (search.old.is_none(), wish.walled) {
                _ if wish.swap => format!("{name} changed places with {shown}"),
                (true, true) => format!("{name} is new, behind walls beside {shown}"),
                (true, false) => format!("{name} is new, in {shown}"),
                (false, true) => format!("{name} stands behind walls beside {shown} now"),
                (false, false) => format!("{name} stands in {shown} now"),
            }),
        );
        answer.insert("objects".into(), json!(ids(group)));
        if !notes.is_empty() {
            answer.insert("also".into(), json!(notes));
        }
        Ok(answer)
    }

    /// Puts the group into the place of a room, or into a part of it, on every storey, and gives
    /// the room the place where the group stood. Says which rooms.
    fn exchange(
        &mut self,
        search: &Search,
        (group, body): (&[ObjectId], &Body),
        place: &Place,
        wish: &Wish,
        old: &Body,
    ) -> Result<(Vec<String>, String), String> {
        let well = old.solid();
        let before: Vec<_> = search
            .levels
            .iter()
            .map(|l| self.contents(l.storey))
            .collect();
        // What it says of the furniture is over: the rooms are furnished again.
        self.put(&search.levels, group, body, place, wish)?;
        let mut notes = Vec::new();
        let mut shown = Vec::new();
        for ((level, spot), before) in search.levels.iter().zip(&place.spots).zip(&before) {
            let region = &level.layout.regions[spot.region];
            let room = region.room.clone().ok_or("the stair cannot be read")?;
            let storey = level.storey;
            if spot.at_wall.contains(&false) {
                // What is left of the room gets the old place when it is beside it.
                let _ = self.attempt(|t| {
                    let freed = t.wall_in(storey, &well)?;
                    let layout = t.layout(storey);
                    t.open_between(&layout, layout.of_room(room.id)?, layout.of_room(freed)?)?;
                    t.erase(vec![freed])
                });
            } else {
                let freed = self.wall_in(storey, &well)?;
                let layout = self.layout(storey);
                let (a, b) = (layout.of_room(room.id)?, layout.of_room(freed)?);
                let points = [a, b].map(|k| layout.regions[k].room.as_ref().map(|r| r.point));
                let [Some(p), Some(q)] = points else {
                    return Err("the stair cannot be read".to_owned());
                };
                self.shift(&[room.id], sub(q, p))?;
                self.shift(&[freed], sub(p, q))?;
                self.set(&[room.id], "name", json!(room.name))?;
            }
            self.empty(region, before)?;
            // A room without a known use stays empty.
            let _ = self.attempt(|t| t.furnish_room(storey, room.id, None));
            shown.push(room.label);
        }
        let snapshot = self.workspace.snapshot();
        let served = |l: &Level| !spatial::children(&snapshot, types::RUN, l.storey).is_empty();
        if search.levels.iter().any(served) {
            notes.push("pipes, ducts and outlets of these rooms stay where they were".to_owned());
        }
        Ok((notes, shown.join(", ")))
    }

    /// The room where a stair stood: its own, or a new one behind a wall with a door.
    fn wall_in(&mut self, storey: ObjectId, well: &Body) -> Result<ObjectId, String> {
        let level = Level {
            storey,
            layout: self.layout(storey),
            obstacles: self.obstacles_but(storey, &[]),
        };
        let find = |layout: &super::layout::Layout| {
            let mut all = layout.regions.iter();
            all.position(|r| inside(&r.polygon, well.center))
                .ok_or("the stair cannot be read")
        };
        let at = find(&level.layout)?;
        if use_of(&level.layout, at) != Some(Use::Stair) {
            let spot = Spot {
                region: at,
                at_wall: free(&level, at, well, true)?,
                gate: 0,
            };
            self.enclose(&level, spot, well, Kind::Stair)?;
            self.still_walkable(&level, at, 1)?;
        }
        let now = self.layout(storey);
        let room = now.regions[find(&now)?].room.as_ref();
        room.map(|r| r.id)
            .ok_or_else(|| "the new room was not placed".to_owned())
    }
}
