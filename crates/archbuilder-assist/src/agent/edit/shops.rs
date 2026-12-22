//! Dwellings of the ground storey that become shops.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use archbuilder_model::element_type::WallType;
use archbuilder_model::foundation::Foundation;
use archbuilder_model::{room, spatial, types};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::layout::{Layout, Side, extents};
use super::openings::{JAMB, along_wall, gaps, site};
use super::uses;
use crate::agent::Answer;
use crate::agent::tools::{Toolbox, read, tool};
use crate::complete::BEARING;
use crate::plan::Use;
use crate::provider::Tool;

/// The least length of outer wall for an entrance and a shop window.
const FRONT: f64 = 3.0;
/// The widths of the entrance, best first; two leaves from the wide one.
const ENTRANCE: [f64; 3] = [1.8, 1.2, 1.0];
/// The widths of a shop window, best first.
const WINDOW: [f64; 5] = [3.0, 2.4, 1.8, 1.2, 0.9];
/// The sill and the height of a shop window.
const SILL: f64 = 0.3;
const HEIGHT: f64 = 2.4;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ConvertToShops {
    /// The dwellings, each by its name (the department of its rooms), its number, or the
    /// identifier of one of its rooms.
    #[serde(default)]
    dwellings: Vec<String>,
    /// The storey; all its dwellings when none is named.
    #[serde(default)]
    storey: Option<String>,
}

pub(super) fn tools() -> Vec<Tool> {
    vec![tool::<ConvertToShops>(
        "convert_to_shops",
        "Turns dwellings of the ground storey into shops: the inner walls that carry nothing go, \
         one wet room stays as a toilet, and each shop gets an entrance and shop windows in its \
         outer wall on the street side. The way from the dwelling to the common hall is closed.",
    )]
}

/// A room of a dwelling with its use and area.
type Found = (ObjectId, Option<Use>, f64);

/// A dwelling: the rooms with one department on a storey.
struct Dwelling {
    name: String,
    storey: ObjectId,
    rooms: Vec<Found>,
}

fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// The free stretches of the outer walls of a region on a side, by wall.
fn front(layout: &Layout, at: usize, side: Side) -> Vec<(ObjectId, (f64, f64))> {
    layout.regions[at]
        .edges
        .iter()
        .filter(|e| e.side() == side)
        .flat_map(|e| {
            layout
                .across(at, e)
                .into_iter()
                .filter(|a| a.region.is_none())
                .filter_map(|a| Some((e.wall, along_wall(layout, e, a.span)?)))
                .collect::<Vec<_>>()
        })
        .collect()
}

impl Toolbox<'_> {
    pub(super) fn convert_to_shops(&mut self, input: &Value) -> Answer {
        let ask: ConvertToShops = read(input)?;
        let dwellings = self.dwellings(&ask)?;
        self.edit(|t| {
            let (mut done, mut also, mut left_out) = (Vec::new(), Vec::new(), Vec::new());
            for dwelling in &dwellings {
                match t.attempt(|t| t.convert(dwelling)) {
                    Ok((text, notes)) => {
                        done.push(text);
                        also.extend(notes);
                    }
                    Err(reason) => left_out.push(format!("{}: {reason}", dwelling.name)),
                }
            }
            if done.is_empty() {
                return Err(left_out.join("; "));
            }
            let mut answer = Map::new();
            answer.insert("done".into(), json!(done));
            for (key, list) in [("also", also), ("left_out", left_out)] {
                if !list.is_empty() {
                    answer.insert(key.into(), json!(list));
                }
            }
            Ok(answer)
        })
    }

    /// The dwellings a request names, in the order of their names.
    fn dwellings(&self, ask: &ConvertToShops) -> Result<Vec<Dwelling>, String> {
        if ask.dwellings.is_empty() && ask.storey.is_none() {
            return Err("say which dwellings or which storey".to_owned());
        }
        let snapshot = self.workspace.snapshot();
        let storey = ask
            .storey
            .as_deref()
            .map(|s| self.storey(Some(s)))
            .transpose()?;
        let mut all: BTreeMap<(ObjectId, String), Vec<Found>> = BTreeMap::new();
        for on in spatial::objects(&snapshot, types::STOREY) {
            if storey.is_some_and(|s| s != on.id) {
                continue;
            }
            for entry in room::of_storey(&snapshot, on.id) {
                if let Some(name) = entry.room.department.clone() {
                    all.entry((on.id, name)).or_default().push((
                        entry.id,
                        uses::of_name(&entry.room.name),
                        entry.area().unwrap_or(0.0),
                    ));
                }
            }
        }
        all.retain(|_, rooms| {
            rooms
                .iter()
                .any(|(_, u, _)| matches!(u, Some(Use::Living | Use::Bedroom | Use::Kitchen)))
        });
        let mut keys: BTreeSet<(ObjectId, String)> = BTreeSet::new();
        for wanted in &ask.dwellings {
            let wanted = wanted.trim();
            let number = digits(wanted);
            let found: Vec<_> = all
                .iter()
                .filter(|((_, name), rooms)| {
                    archbuilder_model::names::same(name, wanted)
                        || (number == wanted && digits(name) == number)
                        || rooms.iter().any(|(id, ..)| id.to_string() == wanted)
                })
                .map(|(key, _)| key.clone())
                .collect();
            if found.is_empty() {
                return Err(format!("there is no dwelling {wanted} there"));
            }
            keys.extend(found);
        }
        let mut out: Vec<Dwelling> = all
            .into_iter()
            .filter(|(key, _)| keys.is_empty() || keys.contains(key))
            .map(|((storey, name), rooms)| Dwelling {
                name,
                storey,
                rooms,
            })
            .collect();
        if out.is_empty() {
            return Err(
                "there are no dwellings there; the department of a room tells its dwelling"
                    .to_owned(),
            );
        }
        out.sort_by_key(|d| {
            (
                d.storey,
                digits(&d.name).parse::<u32>().ok(),
                d.name.clone(),
            )
        });
        Ok(out)
    }

    /// Makes a shop of a dwelling. Says what was done, and what followed.
    fn convert(&mut self, dwelling: &Dwelling) -> Result<(String, Vec<String>), String> {
        let storey = dwelling.storey;
        if self.ground_of(storey)? != storey {
            return Err("only a dwelling on the ground storey can become a shop".to_owned());
        }
        if dwelling
            .rooms
            .iter()
            .any(|(_, u, _)| *u == Some(Use::Stair))
        {
            return Err("it has a stair to another storey".to_owned());
        }
        let wet = [Use::Wc, Use::Bath]
            .iter()
            .find_map(|wanted| {
                let fits = dwelling
                    .rooms
                    .iter()
                    .filter(|(_, u, _)| *u == Some(*wanted));
                fits.min_by(|a, b| a.2.total_cmp(&b.2))
            })
            .ok_or("it has no bathroom or toilet that could stay")?;
        let dry: Vec<ObjectId> = dwelling
            .rooms
            .iter()
            .filter(|(id, u, _)| {
                *id != wet.0 && !matches!(u, Some(Use::Services | Use::Elevator | Use::AirShaft))
            })
            .map(|(id, ..)| *id)
            .collect();
        let main = dwelling
            .rooms
            .iter()
            .filter(|(id, ..)| dry.contains(id))
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .ok_or("it has no room beside its bathroom")?
            .0;

        let before = self.contents(storey);
        let layout = self.layout(storey);
        for id in &dry {
            let region = layout.regions[layout.of_room(*id)?].clone();
            self.empty(&region, &before)?;
            // A shop has its entrance where a terrace was.
            while let Ok(standing) = self.balcony_of(*id, storey, None) {
                let mut gone = standing.guards;
                gone.push(standing.floor);
                self.erase(gone)?;
            }
        }
        self.join_all(storey, main, &dry)?;
        self.close_doors(storey, Some(main))?;

        let shop = self.shop_name(storey)?;
        self.set(&[main], "name", json!(shop))?;
        self.set(&[main, wet.0], "department", json!(shop))?;
        self.leave_the_house(storey, main, wet.0)?;
        let street = self.street_side(false);
        let (side, windows) = self.open_front(storey, main, street)?;

        let layout = self.layout(storey);
        let (at, toilet) = (layout.of_room(main)?, layout.of_room(wet.0)?);
        let doors = |h: &super::layout::Hosted| h.kind != "window";
        if !layout.regions[toilet]
            .edges
            .iter()
            .any(|e| layout.along(e, (0.0, e.length())).into_iter().any(doors))
        {
            self.hang(&layout, at, Some(toilet), false, 0.8)?;
        }
        if wet.1 == Some(Use::Bath) {
            self.set(&[wet.0], "name", json!(uses::name(Use::Wc, self.turkish())))?;
        }
        let furnished =
            !spatial::children(&self.workspace.snapshot(), types::COMPONENT, storey).is_empty();
        if furnished {
            if wet.1 == Some(Use::Bath) {
                // What does not fit in the shape stays as it is.
                let _ = self.attempt(|t| t.furnish_room(storey, wet.0, Some(Use::Wc)));
            }
            let _ = self.attempt(|t| t.furnish_room(storey, main, Some(Use::Shop)));
        }
        let mut notes = self.rehang_devices(storey, main, &before)?;
        if street.is_some_and(|s| s != side.name()) {
            notes.push(format!(
                "{} is not on the street side, {}",
                self.name_of(main),
                street.unwrap_or_default()
            ));
        }
        notes.extend(self.refit(storey, &before)?);
        Ok((
            format!(
                "{} is now {}: an entrance on the {} side, {windows} shop windows and a toilet",
                dwelling.name,
                self.name_of(main),
                side.name()
            ),
            notes,
        ))
    }

    /// The first free name of a shop in the building.
    fn shop_name(&self, storey: ObjectId) -> Result<String, String> {
        let snapshot = self.workspace.snapshot();
        let taken: BTreeSet<String> = self
            .stack(self.building_of(storey)?)
            .iter()
            .flat_map(|f| spatial::children(&snapshot, types::ROOM, f.id))
            .filter_map(|o| Some(types::text(&o.values, types::room::NAME)?.to_owned()))
            .collect();
        let word = uses::name(Use::Shop, self.turkish());
        (1..=taken.len() + 1)
            .map(|n| format!("{word} {n}"))
            .find(|n| !taken.contains(n))
            .ok_or_else(|| "there is no free name for a shop".to_owned())
    }

    /// Takes the walls away between the rooms of a shop, so that `main` is all that is left.
    fn join_all(
        &mut self,
        storey: ObjectId,
        main: ObjectId,
        rooms: &[ObjectId],
    ) -> Result<(), String> {
        let mut left: Vec<ObjectId> = rooms.iter().copied().filter(|r| *r != main).collect();
        while !left.is_empty() {
            let layout = self.layout(storey);
            let at = layout.of_room(main)?;
            let mut why = None;
            let mut joined = None;
            for room in &left {
                let other = layout.of_room(*room)?;
                if let Some(wall) = self.carrying(&layout, at, other) {
                    why = Some(format!(
                        "{wall} between {} and {} carries the floor above",
                        layout.regions[at].label(),
                        layout.regions[other].label()
                    ));
                    continue;
                }
                match self.attempt(|t| t.open_between(&layout, at, other)) {
                    Ok(_) => {
                        joined = Some(*room);
                        break;
                    }
                    Err(reason) => {
                        why.get_or_insert(reason);
                    }
                }
            }
            let Some(room) = joined else {
                return Err(why.unwrap_or_default());
            };
            self.erase(vec![room])?;
            left.retain(|r| *r != room);
        }
        Ok(())
    }

    /// The name of a wall between two regions that carries.
    fn carrying(&self, layout: &Layout, a: usize, b: usize) -> Option<String> {
        let snapshot = self.workspace.snapshot();
        let founded: Vec<ObjectId> = spatial::objects(&snapshot, types::FOUNDATION)
            .iter()
            .filter_map(|o| Foundation::from_values(&o.values)?.wall)
            .collect();
        let frame = !spatial::children(&snapshot, types::COLUMN, layout.storey).is_empty();
        let carries = |id: ObjectId| {
            let kind = || {
                let wall = spatial::get(&snapshot, id)?;
                let kind = match wall.values.get(types::wall::WALL_TYPE)? {
                    Some(arc_doc::Value::Reference(id)) => spatial::get(&snapshot, *id)?,
                    _ => return None,
                };
                WallType::from_values(&kind.values)
            };
            founded.contains(&id)
                || kind().is_some_and(|k| k.load_bearing)
                || (!frame && layout.wall(id).is_some_and(|w| w.thickness >= BEARING))
        };
        layout.regions[a]
            .edges
            .iter()
            .filter(|e| layout.across(a, e).iter().any(|x| x.region == Some(b)))
            .find(|e| carries(e.wall))
            .map(|e| layout.wall_name(e.wall))
    }

    /// Takes away the doors that lead from the shop to anything but its toilet.
    fn leave_the_house(
        &mut self,
        storey: ObjectId,
        main: ObjectId,
        wet: ObjectId,
    ) -> Result<(), String> {
        let layout = self.layout(storey);
        let own = [layout.of_room(main)?, layout.of_room(wet)?];
        let doors = layout.hosted.iter().filter(|h| {
            let at = site(&layout, h);
            h.kind != "window"
                && at.facade.is_none()
                && at.rooms.iter().any(|r| own.contains(r))
                && at.rooms.iter().any(|r| !own.contains(r))
        });
        let doors = doors.map(|h| h.id).collect();
        self.erase(doors)
    }

    /// The sides where a shop can open, best first: the street, where shops of the storey have
    /// their entrances, where the house has its own, then the longer ones.
    fn open_sides(layout: &Layout, at: usize, street: Option<&str>) -> Vec<Side> {
        let doors: Vec<(bool, Side)> = layout
            .hosted
            .iter()
            .filter(|h| h.kind == "door")
            .filter_map(|h| {
                let site = site(layout, h);
                let room = layout.regions[*site.rooms.first()?].room.as_ref()?;
                Some((uses::of_name(&room.name) == Some(Use::Shop), site.facade?))
            })
            .collect();
        let longest = |side: Side| {
            let walls = front(layout, at, side);
            walls.iter().map(|(_, s)| s.1 - s.0).fold(0.0, f64::max)
        };
        let mut sides = Side::ALL.to_vec();
        sides.retain(|s| longest(*s) >= FRONT);
        sides.sort_by(|a, b| {
            let rank = |s: Side| {
                let known = street == Some(s.name());
                (
                    known,
                    doors.contains(&(true, s)),
                    doors.contains(&(false, s)),
                )
            };
            let by_door = rank(*b).cmp(&rank(*a));
            by_door.then(longest(*b).total_cmp(&longest(*a)))
        });
        sides
    }

    /// Makes the entrance and the shop windows on the best side that takes them. Gives the side
    /// and the number of windows.
    fn open_front(
        &mut self,
        storey: ObjectId,
        main: ObjectId,
        street: Option<&str>,
    ) -> Result<(Side, usize), String> {
        let layout = self.layout(storey);
        let mut why = format!("none of its outer walls is {FRONT} m long");
        for side in Self::open_sides(&layout, layout.of_room(main)?, street) {
            match self.attempt(|t| t.open_side(storey, main, side)) {
                Ok(windows) => return Ok((side, windows)),
                Err(reason) => why = reason,
            }
        }
        Err(why)
    }

    fn open_side(&mut self, storey: ObjectId, main: ObjectId, side: Side) -> Result<usize, String> {
        let layout = self.layout(storey);
        let at = layout.of_room(main)?;
        let walls = front(&layout, at, side);
        let old = layout.hosted.iter().filter(|h| {
            walls
                .iter()
                .any(|(w, s)| h.wall == *w && h.item.distance > s.0 && h.item.distance < s.1)
        });
        let old = old.map(|h| h.id).collect();
        self.erase(old)?;

        let door = self
            .widest(storey, main, side, true)?
            .or(self.widest(storey, main, side, false)?);
        let (wall, low, high) =
            door.ok_or("there is no free place for an entrance in its outer wall")?;
        let width = ENTRANCE
            .into_iter()
            .find(|w| w + 2.0 * JAMB <= high - low)
            .ok_or("there is no free place for an entrance in its outer wall")?;
        let double = width >= ENTRANCE[0];
        self.act(
            "archbuilder.door.place",
            json!({
                "wall": wall.to_string(), "distance": f64::midpoint(low, high), "width": width,
                "height": 2.1, "operation": if double { "double_swing" } else { "single_swing" },
            }),
        )?;
        let mut windows = 0;
        while let Some((wall, low, high)) = self.widest(storey, main, side, false)? {
            let Some(width) = WINDOW.into_iter().find(|w| w + 2.0 * JAMB <= high - low) else {
                break;
            };
            let high_wall = self.layout(storey).wall(wall).map_or(3.0, |w| w.height);
            // A long part takes its windows from the left, a short one in the middle.
            let at = if high - low > 2.0 * width {
                low + 2.0 * JAMB + width / 2.0
            } else {
                f64::midpoint(low, high)
            };
            self.act(
                "archbuilder.window.place",
                json!({
                    "wall": wall.to_string(), "distance": at, "width": width, "sill": SILL,
                    "height": HEIGHT.min(high_wall - SILL - 0.1), "operation": "fixed",
                }),
            )?;
            windows += 1;
        }
        if windows == 0 {
            return Err("there is no free place for a shop window beside the entrance".to_owned());
        }
        Ok(windows)
    }

    /// The widest part of the front of a shop between its openings and the columns, with
    /// `devices` also between what hangs on the wall: the wall, and the ends of the part.
    fn widest(
        &self,
        storey: ObjectId,
        main: ObjectId,
        side: Side,
        devices: bool,
    ) -> Result<Option<(ObjectId, f64, f64)>, String> {
        let layout = self.layout(storey);
        let at = layout.of_room(main)?;
        let mut things: Vec<Vec<super::layout::P>> = self
            .obstacles(storey)
            .into_iter()
            .map(|o| o.points)
            .collect();
        if devices {
            things.extend(self.outlines(storey));
        }
        let mut best: Option<(ObjectId, f64, f64)> = None;
        for (id, stretch) in front(&layout, at, side) {
            let Some(wall) = layout.wall(id) else {
                continue;
            };
            let d = wall.tangent_at(0.0);
            let reach = wall.thickness / 2.0 + 0.1;
            let mut cuts: Vec<(f64, f64)> = things
                .iter()
                .map(|t| extents(t, wall.start, d, [-d[1], d[0]]))
                .filter(|[_, across]| across.0 < reach && across.1 > -reach)
                .map(|[along, _]| along)
                .collect();
            cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
            for gap in gaps(&layout, id, stretch, None) {
                let mut from = gap.0;
                for (low, high) in cuts.iter().copied().chain([(gap.1, gap.1)]) {
                    let to = low.min(gap.1);
                    if to > from && best.is_none_or(|b| to - from > b.2 - b.1) {
                        best = Some((id, from, to));
                    }
                    from = from.max(high);
                }
            }
        }
        Ok(best)
    }
}
